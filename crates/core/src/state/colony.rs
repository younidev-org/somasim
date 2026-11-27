//! Own a seeded colony's agents, shared rules, bounds, and random stream.
//!
//! Seed founders in population declaration order and retain the resolved rules for later
//! steps. Each cell stores its population slot so the configuration can be reused by
//! founders and descendants without copying rates or lookup tables into live state.
//!
//! The colony delegates transitions to the common scheduler. A caller can supply field slots
//! directly, while [World](crate::World) owns those slots and the completed time index for
//! full simulations. Both entry points use the same mutation and draw order.
use crate::diagnostic::DiagnosticCode;

// Bring together the types and operations needed to initialize and advance a colony.
use crate::{
    // Construct each founder before adding it to the live storage.
    Cell,
    // Apply the same live-cell ceiling to seeding and later divisions.
    MAX_CELLS,
    // Read validated seed geometry and rule inputs.
    Population,
    // Tie each founder to its declaration-order rule slot.
    PopulationId,
    // Let callers supply the grids advanced alongside the colony.
    ScalarField,
    SphericalMechanics,
    // Resolve shared population settings before any cell acts.
    behavior::Rules,
    // Apply the same wall constraint to founders as to later cells.
    environment::mechanics::confine,
    // Seed positions and volumes using the same geometry as lifecycle rules.
    math::{sample_ball, sphere_volume},
    // Delegate phase ordering to the common transition.
    scheduler,
    state::agent::Agents,
};
// Return a capacity error before publishing a partially seeded colony.
use anyhow::{Result, ensure};
// Initialize one repeatable random stream for the life of the colony.
use rand::{SeedableRng, rngs::SmallRng};

/// A seeded colony with fixed population rules and ordered live-agent storage.
///
/// Storage indices are local to a pass because removal can shift them. Use
/// [Cell::id] to track a cell across steps.
pub struct Colony {
    /// Ordered live cells and the next unique cell identity.
    agents: Agents,
    /// Fixed resolved rule sets indexed by population declaration slot.
    rules: Vec<Rules>,
    /// Lower and upper wall coordinates shared by all three axes, in µm.
    bounds_um: [f64; 2],
    /// Run-local random state shared by seeding and all stochastic step phases.
    rng: SmallRng,
    /// Additional authored state exists only when a program needs it.
    pub(super) authored: Option<scheduler::authored::Program>,
}

// Expose initialization and stepping while keeping mutable state owned by the colony.
impl Colony {
    /// Seed a colony from validated population parameters and cubic bounds. Assign IDs and
    /// consume random samples in declaration order, keeping an entry for every population even
    /// when it has no founders.
    ///
    /// # Parameters
    /// - `bounds_um`: Inclusive lower and upper cubic wall coordinates in µm.
    /// - `seed`: Run seed controlling founder placement and subsequent random draws.
    /// - `populations`: Validated declarations in the order used for population IDs and rule
    ///   lookup.
    ///
    /// # Returns
    /// A colony with seeded founders, resolved rules, and its own random stream.
    ///
    /// # Errors
    /// Returns an error if initial live-cell count would exceed the engine limit.
    pub fn new(bounds_um: [f64; 2], seed: u32, populations: &[Population]) -> Result<Self> {
        // Build the initial colony locally so a capacity error cannot publish partial state.
        let mut colony = Self {
            // Reserve a fresh ID sequence for this run.
            agents: Agents::new(),
            // Fill rule slots in declaration order, including populations without founders.
            rules: Vec::new(),
            // Retain the same cube for founder placement and every later step.
            bounds_um,
            // Widen the input seed without changing its value.
            rng: SmallRng::seed_from_u64(u64::from(seed)),
            // Keep the fixed-rule path independent of authored state allocations.
            authored: None,
        };
        // Bind both the founders and their rules to the same declaration slot.
        for (index, population) in populations.iter().enumerate() {
            // Reject an oversized founder batch before allocating any cells in it.
            ensure!(
                // Count the existing founders and the proposed batch together.
                colony.agents.cells.len() + population.count as usize <= MAX_CELLS,
                // Expose the same capacity limit used for later division.
                DiagnosticCode::CellCapacity.error(format_args!(
                    "Rust backend supports at most {MAX_CELLS} live cells"
                ))
            );
            // Resolve settings once so daughters can inherit rules by population ID.
            colony.rules.push(Rules::from_population(population));
            // Consume samples and allocate IDs in founder order.
            for _ in 0..population.count {
                // Consume the same draw sequence for a point seed and a seed ball.
                let offset = sample_ball(&mut colony.rng);
                // Build the founder at its proposed center before applying walls.
                let mut cell = Cell {
                    // Use the monotonic ID rather than the current vector length.
                    id: colony.agents.next_id,
                    // Scale the unit-ball sample in each physical coordinate.
                    position_um: std::array::from_fn(|axis| {
                        // Translate the offset by the configured center in micrometers.
                        population.center_um[axis] + population.radius_um * offset[axis]
                    }),
                    // Keep the rule reference compact and distinct from agent identity.
                    population: PopulationId::from_index(index),
                    // Let the first observation decide whether the founder arrests.
                    arrested: false,
                    // Store volume because growth and division operate on it.
                    volume_um3: sphere_volume(population.diameter_um),
                };
                // Move wall-adjacent centers inward so the sphere fits.
                confine(&mut cell, bounds_um);
                // Publish the founder in seeded traversal order and index its ID.
                colony.agents.append([cell]);
                // Reserve the following ID only after inserting this founder.
                colony.agents.next_id += 1;
            }
        }
        // Publish the initial state after every population passes the capacity check.
        Ok(colony)
    }

    /// Borrow the live cells in scheduler traversal order. Use cell IDs to track individuals
    /// across steps because removal can shift positions in this slice.
    ///
    /// # Parameters
    /// - `self`: Colony to observe after initialization or a completed step.
    ///
    /// # Returns
    /// A borrowed slice in traversal order. Use cell IDs for tracking across steps.
    pub fn cells(&self) -> &[Cell] {
        // Borrow the ordered storage so callers can observe without reallocating it.
        &self.agents.cells
    }

    /// Find a live agent by stable ID after initialization or a completed step. Use this
    /// to follow an individual across storage compaction.
    ///
    /// # Parameters
    /// - `self`: Colony at an observable boundary.
    /// - `id`: Run-local stable cell ID.
    ///
    /// # Returns
    /// The live cell, or `None` if the ID is absent.
    pub fn cell(&self, id: u64) -> Option<&Cell> {
        // Delegate slot resolution to the owner that commits births and deaths.
        self.agents.cell(id)
    }

    /// Advance this colony with caller-owned field slots through the same scheduler used by
    /// the world. Keep slots in declaration order and use the world when cells, fields, and
    /// the completed step index need a single owner.
    ///
    /// # Parameters
    /// - `self`: Colony whose agents and random stream advance together.
    /// - `fields`: Caller-owned field slots in declaration order, including inactive slots.
    ///
    /// # Returns
    /// Success once the shared scheduler completes all phases.
    ///
    /// # Errors
    /// Returns an error for an unavailable required field or an oversized projected
    /// generation. No state is committed on rejection.
    pub fn step(&mut self, fields: &mut [Option<ScalarField>]) -> Result<()> {
        // Standalone colonies retain the sequential positional contact policy.
        self.step_world(fields, None, false, 0, None, &mut |_, _| {})
    }

    /// Advance the optional authored program at the world's starting step index.
    ///
    /// # Parameters
    /// - `self`: Colony with the live generation and its random stream.
    /// - `fields`: Field grids owned by the world.
    /// - `mechanics`: The selected contact integration policy.
    /// - `snapshot_contacts`: Select snapshot overlap corrections when no force law is supplied.
    /// - `step`: The last committed step.
    /// - `pool`: Optional pool used only for numerical phases.
    /// - `observe`: Phase-duration observer.
    ///
    /// # Returns
    /// Success after the selected scheduler publishes a completed generation.
    ///
    /// # Errors
    /// Propagates planning failures without changing the committed generation.
    pub(super) fn step_world(
        &mut self,
        fields: &mut [Option<ScalarField>],
        mechanics: Option<SphericalMechanics>,
        snapshot_contacts: bool,
        step: u32,
        pool: Option<&rayon::ThreadPool>,
        observe: &mut dyn FnMut(crate::StepPhase, std::time::Duration),
    ) -> Result<()> {
        // Both schedulers use the same numerical settings and worker budget.
        let inputs = scheduler::StepInputs {
            // Preserve native rule slot order.
            rules: &self.rules,
            // Lend the world's mutable grid slots.
            fields,
            // Preserve the cube used for founder placement.
            bounds: self.bounds_um,
            // Use the selected contact law in either scheduler.
            mechanics,
            // Keep overlap policy independent of worker selection.
            snapshot_contacts,
            // The authored scheduler uses the index for age and lifecycle.
            step,
            // Pass a pool only when selected explicitly by the world caller.
            pool,
        };
        // Models without an authored state layout keep the fixed transition order.
        if let Some(program) = &mut self.authored {
            // The transaction publishes its tentative draws only on success.
            scheduler::authored::step(&mut self.agents, program, inputs, &mut self.rng, observe)
        } else {
            // The fixed path shares mechanics and transport, but keeps its existing biological plan.
            scheduler::step(&mut self.agents, inputs, &mut self.rng, observe)
        }
    }
}

// Compile isolated colony checks only in test builds.
#[cfg(test)]
// Keep the test body outside the production source tree.
#[path = "../../tests/unit/colony.rs"]
// Load the tests as a child module so they can inspect private colony state.
mod tests;
