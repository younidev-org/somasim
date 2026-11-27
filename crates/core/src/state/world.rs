//! Own the colony, field slots, and index of the last completed transition.
//!
//! The checked constructor validates resolved inputs before seeding and records the selected
//! mechanics settings. During execution, the world delegates to the same scheduler as the
//! colony and publishes the next index only after it succeeds.
//!
//! Keeping the time index with both sides of the cell-field coupling lets observers read
//! positions, identities, and concentrations from one completed state. Validation and
//! capacity errors preserve that boundary, so a caller can inspect the prior state and a
//! retry begins with the same committed RNG.

// Compose the same colony and fields used by the shared scheduler.
use crate::diagnostic::DiagnosticCode;
use crate::{
    Cell, Colony, Population, ScalarField, SphericalMechanics, scheduler::authored::Program,
};
// Report step-index overflow before advancing the state.
use anyhow::{Context, Result};
use somasim_model::rules::{Expr, RuleProgram, Value};

/// Owns both sides of the cell–field exchange so the runtime reads matching
/// cells, concentrations, and time from a single completed transition.
pub struct World {
    /// Agent storage, population rules, bounds, and random stream for this run.
    colony: Colony,
    /// Field grids indexed by declaration order, including inactive slots.
    fields: Vec<Option<ScalarField>>,
    /// Index of the last completed state, with zero reserved for initialization.
    step_index: u32,
    /// Optional force settings selected at run construction.
    spherical_mechanics: Option<SphericalMechanics>,
    /// Whether positional contact reads a frozen geometry per sweep.
    snapshot_contacts: bool,
}

// Expose observation and transition through one owner so cells, fields, and time stay aligned.
impl World {
    /// Install checked rule definitions at step zero. Runtime callers supply native rule
    /// slots for named populations followed by slots for newly created agent types.
    ///
    /// # Parameters
    /// - `self`: Owned world at step zero with native populations already initialized.
    /// - `definitions`: Compiler-checked types, expressions, and action targets.
    /// - `type_slots`: Type index of every native population slot.
    /// - `creation_slots`: Optional generated native slot for each type.
    /// - `diameters`: Validated initial diameters in type order, in µm.
    /// - `named_populations`: Number of authored founder populations.
    /// - `time_step_min`: Physical interval of one transition.
    ///
    /// # Returns
    /// World with an initialized authored state layout.
    ///
    /// # Errors
    /// Reports an inconsistent slot binding or late installation.
    pub fn with_authored(
        mut self,
        definitions: RuleProgram,
        type_slots: Vec<usize>,
        creation_slots: Vec<Option<usize>>,
        diameters: Vec<f64>,
        named_populations: usize,
        time_step_min: f64,
    ) -> Result<Self> {
        // A second installation would replace persistent state and queued creation events.
        anyhow::ensure!(
            self.step_index == 0 && self.colony.authored.is_none(),
            DiagnosticCode::InvalidRuleValue
                .error("authored state must be installed once at step zero")
        );
        self.colony.authored = Some(Program::new(
            definitions,
            type_slots,
            creation_slots,
            diameters,
            named_populations,
            time_step_min,
            self.cells(),
        )?);
        Ok(self)
    }

    /// Resolve a live agent's concrete authored type. Fixed worlds omit this metadata.
    ///
    /// # Parameters
    /// - `self`: Completed world supplying the immutable type layout.
    /// - `id`: Run-local stable agent ID.
    ///
    /// # Returns
    /// The slot in the installed type program, if the agent is live and has authored state.
    pub fn agent_type(&self, id: u64) -> Option<usize> {
        // Match the current rule slot so a daughter transition can change its concrete type.
        let program = self.colony.authored.as_ref()?;
        self.cell(id).map(|cell| program.ty(cell))
    }

    /// Resolve a live agent's immediate container by stable ID at the completed step.
    ///
    /// # Parameters
    /// - `self`: Completed world owning containment edges.
    /// - `id`: Run-local stable agent ID.
    ///
    /// # Returns
    /// The direct container ID when present. Test live lookup to distinguish absence from a free agent.
    pub fn agent_container(&self, id: u64) -> Option<u64> {
        // Return a single ownership edge so callers can measure direct contents.
        self.colony.authored.as_ref()?.parent(id)
    }

    /// Borrow persistent state values in the live agent's compiled type-layout order.
    ///
    /// # Parameters
    /// - `self`: Completed world holding the committed values.
    /// - `id`: Run-local stable agent ID.
    ///
    /// # Returns
    /// An immutable ordered slice, or no value when the ID or authored program is absent.
    pub fn agent_state(&self, id: u64) -> Option<&[Value]> {
        // Consumers share the type definition instead of cloning a state name map per agent.
        self.colony.authored.as_ref()?.values(id)
    }

    /// Evaluate a checked Boolean predicate over the published world without drawing randomness.
    ///
    /// # Parameters
    /// - `self`: Completed world supplying agents, field grids, and the step index.
    /// - `id`: Live agent selected by a count declaration.
    /// - `predicate`: Boolean expression compiled for this agent's concrete layout.
    ///
    /// # Returns
    /// Whether this agent contributes to the measured count.
    ///
    /// # Errors
    /// Reports missing authored state or a numerical evaluation failure.
    pub fn measurement_predicate(&self, id: u64, predicate: &Expr) -> Result<bool> {
        let program = self
            .colony
            .authored
            .as_ref()
            .context("measurement predicate requires an authored program")?;
        let cell = self
            .cell(id)
            .context("measurement agent is no longer live")?;
        program.predicate(
            self.cells(),
            cell,
            self.fields(),
            self.step_index,
            predicate,
        )
    }
    /// Validate resolved experiment inputs and construct step zero. Use this
    /// entry point when loading a run through an adapter such as the shared runtime.
    ///
    /// # Parameters
    /// - `bounds_um`: Lower and upper cubic wall coordinates in µm.
    /// - `seed`: Seed for founder placement and subsequent draws.
    /// - `time_step_min`: Physical interval of one transition in minutes.
    /// - `populations`: Resolved founder and rule settings in declaration order.
    /// - `fields`: Owned, initialized field slots in declaration order.
    /// - `mechanics`: Optional spherical force settings for the same interval.
    ///
    /// # Returns
    /// A world at step zero with all rule dependencies available.
    ///
    /// # Errors
    /// Returns an error for invalid geometry, time, mechanics, rule values or
    /// references, or a founder count above the live-cell limit.
    pub fn from_resolved(
        bounds_um: [f64; 2],
        seed: u32,
        time_step_min: f64,
        populations: &[Population],
        fields: Vec<Option<ScalarField>>,
        mechanics: Option<SphericalMechanics>,
    ) -> Result<Self> {
        // Reject invalid domain and time settings before allocating founders.
        super::world_validation::validate_geometry(bounds_um, time_step_min)?;
        // Validate cross-references in the order they were authored.
        super::world_validation::validate_fields(&fields, bounds_um)?;
        super::world_validation::validate_mechanics(mechanics, time_step_min)?;
        super::world_validation::validate_populations(populations, &fields, bounds_um)?;
        // Construct the world only after cross-input validation succeeds.
        let mut world = Self::new(bounds_um, seed, populations, fields)?;
        // The validated policy is fixed for this run.
        world.spherical_mechanics = mechanics;
        // Expose cells and fields together at the initialized boundary.
        Ok(world)
    }

    /// Initialize step zero from caller-validated populations and field grids.
    /// Use [Self::from_resolved] for inputs from an external loader. This constructor
    /// assumes valid bounds, population parameters, and compatible field geometry. Supply field slots in
    /// declaration order so cell rules and the runtime resolve the same grid indices.
    ///
    /// # Parameters
    /// - `bounds_um`: Inclusive lower and upper cubic wall coordinates in µm.
    /// - `seed`: Seed for founder placement and the run’s random stream.
    /// - `populations`: Validated population declarations in population ID order.
    /// - `fields`: Owned field slots in declaration order. Preserve empty slots for inactive
    ///   fields.
    ///
    /// # Returns
    /// The initialized world at completed step zero.
    ///
    /// # Errors
    /// Returns an error if founder initialization exceeds the live-cell limit.
    pub fn new(
        bounds_um: [f64; 2],
        seed: u32,
        populations: &[Population],
        fields: Vec<Option<ScalarField>>,
    ) -> Result<Self> {
        // Construct one owner for all state that will be sampled together.
        Ok(Self {
            // Propagate invalid founder capacity before returning a world.
            colony: Colony::new(bounds_um, seed, populations)?,
            // Keep inactive slots so field IDs still match declaration order.
            fields,
            // Expose the initialized state as the first snapshot before any rules act.
            step_index: 0,
            // Preserve the positional baseline for callers without force settings.
            spherical_mechanics: None,
            // Keep existing engine callers on the ordered solver by default.
            snapshot_contacts: false,
        })
    }

    /// Select snapshot-based overlap correction before stepping. Worker count controls
    /// only dispatch, so this contact policy has the same trajectory at every budget.
    ///
    /// # Parameters
    /// - `self`: Initialized world whose contact solver is being selected.
    ///
    /// # Returns
    /// World configured for snapshot overlap corrections when no force law is selected.
    pub fn with_snapshot_contacts(mut self) -> Self {
        // Select the overlap algorithm without touching seeded founders.
        self.snapshot_contacts = true;
        // Return the same owner for the runtime's later setup.
        self
    }

    /// Select the spherical force solver using caller-validated settings.
    /// Use [Self::from_resolved] to validate external settings against the world time step.
    ///
    /// # Parameters
    /// - `self`: Initialized world.
    /// - `settings`: Validated force integration settings for the experiment.
    ///
    /// # Returns
    /// The world configured to use snapshot-based force integration.
    pub fn with_spherical_mechanics(mut self, settings: SphericalMechanics) -> Self {
        // Keep the same settings for every subsequent world step.
        self.spherical_mechanics = Some(settings);
        // Preserve the initialized agents and field state.
        self
    }

    /// Return the number of completed transitions. Use it with the configured time step to
    /// timestamp snapshots, including the initialized world at step zero.
    ///
    /// # Parameters
    /// - `self`: World whose completed state is being observed.
    ///
    /// # Returns
    /// The completed transition count. Zero represents initialization.
    pub fn step_index(&self) -> u32 {
        // Return the committed index rather than a count of attempted steps.
        self.step_index
    }

    /// Borrow the live cells at the current completed boundary. Read the field slots and step
    /// index from the same world before advancing it to build a consistent snapshot.
    ///
    /// # Parameters
    /// - `self`: World to observe at the current completed boundary.
    ///
    /// # Returns
    /// A borrowed slice of live cells in traversal order.
    pub fn cells(&self) -> &[Cell] {
        // Read the live cells from the same owner that supplies fields and time.
        self.colony.cells()
    }

    /// Find a live agent by stable ID in the completed world. Newborns become visible
    /// after their birth step succeeds, and removed IDs cease to resolve.
    ///
    /// # Parameters
    /// - `self`: World at its current completed boundary.
    /// - `id`: Run-local stable cell ID.
    ///
    /// # Returns
    /// The live cell in the same state as `cells()`, or `None` if the ID is absent.
    pub fn cell(&self, id: u64) -> Option<&Cell> {
        // Resolve the identity against the same colony that supplies the live slice.
        self.colony.cell(id)
    }

    /// Borrow field slots at the current completed boundary. Empty slots preserve declaration
    /// indices so inactive fields cannot shift the targets of rules or exports.
    ///
    /// # Parameters
    /// - `self`: World to observe at the current completed boundary.
    ///
    /// # Returns
    /// A borrowed slice of field slots, including inactive entries.
    pub fn fields(&self) -> &[Option<ScalarField>] {
        // Borrow the grids so exporters can read the completed state without copying it.
        &self.fields
    }

    /// Advance one completed transition and publish the next index after the scheduler
    /// succeeds. Overflow or scheduler rejection leaves the preceding completed state
    /// available for inspection.
    ///
    /// # Parameters
    /// - `self`: World whose colony, fields, random stream, and completed index advance
    ///   together.
    ///
    /// # Returns
    /// Success once the scheduler finishes and the world publishes the next index.
    ///
    /// # Errors
    /// Returns an error for step index overflow, unavailable required fields, or an oversized
    /// projected generation. The previous completed state remains available.
    pub fn step(&mut self) -> Result<()> {
        // Use the same transition while discarding timing observations.
        self.step_timed(|_, _| {})
    }

    /// Advance one transition and report elapsed wall time as each phase completes.
    /// Use this to accumulate performance data outside the scientific snapshots.
    ///
    /// # Parameters
    /// - `self`: World to advance from its last completed state.
    /// - `observe`: Callback receiving completed phases and their elapsed durations.
    ///
    /// # Returns
    /// Success once the next world index is published.
    ///
    /// # Errors
    /// Returns an error for index overflow or scheduler rejection.
    pub fn step_timed(
        &mut self,
        observe: impl FnMut(crate::StepPhase, std::time::Duration),
    ) -> Result<()> {
        // No Rayon work is scheduled for standalone or reference callers.
        self.step_with_pool(None, observe)
    }

    /// Advance one transition using an optional caller-owned pool. Only numerical
    /// kernels can use workers, so the callback and biological commits remain ordered.
    ///
    /// # Parameters
    /// - `self`: World at its last completed step.
    /// - `pool`: Bounded pool for force evaluation and transport, or none for reference execution.
    /// - `observe`: Callback receiving each phase's elapsed wall time.
    ///
    /// # Returns
    /// Success once the next world index has been published.
    ///
    /// # Errors
    /// Returns index overflow or a rejected transition without publishing a new step.
    pub fn step_with_pool(
        &mut self,
        pool: Option<&rayon::ThreadPool>,
        mut observe: impl FnMut(crate::StepPhase, std::time::Duration),
    ) -> Result<()> {
        // Reject index overflow before the scheduler can commit any effects.
        // Calculate the next index before giving the scheduler mutable access.
        let next = self
            // Start from the last successfully completed step.
            .step_index
            // Detect overflow instead of wrapping the timeline to step zero.
            .checked_add(1)
            // Return a specific error while the world still holds the preceding state.
            .context(DiagnosticCode::StepIndexOverflow.error("step index overflow"))?;
        // Publish neither a new index nor a snapshot if the transition is rejected.
        self.colony.step_world(
            &mut self.fields,
            self.spherical_mechanics,
            // Contact visibility does not depend on the current pool.
            self.snapshot_contacts,
            self.step_index,
            // Supply workers only to independently scheduled numerical tasks.
            pool,
            &mut observe,
        )?;
        // Readers use this index to associate both cell and field snapshots with time.
        self.step_index = next;
        // Report success only after the state and index refer to the same step.
        Ok(())
    }
}
