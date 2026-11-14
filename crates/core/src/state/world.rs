//! Owns the colony, scalar fields, and the index of their last completed transition.

// Compose the same colony and fields used by the shared scheduler.
use crate::{Cell, Colony, Population, ScalarField, SphericalMechanics};
// Report step-index overflow before advancing the state.
use anyhow::{Context, Result, ensure};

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
}

// Expose observation and transition through one owner so cells, fields, and time stay aligned.
impl World {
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
        // Bound geometry before evaluating sphere volumes or seeding positions.
        let [min, max] = bounds_um;
        // Use the same coordinate envelope as the source validator.
        ensure!(
            min >= -1e6 && max <= 1e6 && min < max,
            "invalid world bounds"
        );
        // All scaled rates and mechanics share the caller's positive physical interval.
        ensure!(
            time_step_min.is_finite() && time_step_min >= f64::MIN_POSITIVE,
            "invalid world time step"
        );
        // Compare each grid against the same geometry used by cell positions.
        for field in fields.iter().flatten() {
            // Read exported spacing directly to avoid reconstructing bounds through rounding.
            let (origin, spacing, resolution) = field.geometry();
            // Use the same spacing expression as field initialization.
            ensure!(
                origin == min && spacing == (max - min) / (resolution - 1) as f64,
                "field geometry differs from world bounds"
            );
        }
        // Check the optional solver before any agent draws or allocation.
        if let Some(settings) = mechanics {
            // Match the source validator's limits on the force and integration terms.
            ensure!(
                settings.time_step_min == time_step_min
                    && (0.0..=f64::MAX).contains(&settings.adherence)
                    && (f64::MIN_POSITIVE..=f64::MAX).contains(&settings.max_displacement_um)
                    && (0.0..=1e6).contains(&settings.interaction_margin_um)
                    && (0.0..=1e12).contains(&settings.repulsion)
                    && (0.0..=1e12).contains(&settings.attraction),
                "invalid spherical mechanics settings"
            );
        }
        // Check every declaration, including populations with no founders.
        for (index, population) in populations.iter().enumerate() {
            // Lengths must fit the cube and growth must be representable per step.
            let width = max - min;
            // Inclusive ranges reject nonfinite inputs as well as bad magnitudes.
            ensure!(
                (0.01..=width).contains(&population.diameter_um)
                    && (0.0..=width).contains(&population.radius_um)
                    && (0.0..=width).contains(&population.movement_um)
                    && (0.0..=f64::MAX).contains(&population.growth_um3_per_step)
                    && population
                        .divide_at_um
                        .is_none_or(|v| (population.diameter_um..=width).contains(&v))
                    && population.center_um.iter().all(
                        |&x| x - population.radius_um >= min && x + population.radius_um <= max
                    ),
                "invalid geometry or lifecycle settings for population {index}"
            );
            // Verify explicit division settings before any cell can stage a birth.
            if let Some(rule) = population.division {
                // The resolved axis is unit length and the ratio preserves positive volumes.
                ensure!(
                    population.divide_at_um.is_some()
                        && (1e-6..=1e6).contains(&rule.daughter_to_parent_ratio)
                        && rule.axis.is_none_or(|axis| {
                            // Check normalization within floating-point rounding error.
                            (axis.iter().map(|v| v * v).sum::<f64>() - 1.0).abs() <= 1e-12
                        }),
                    "invalid division settings for population {index}"
                );
            }
            // Check the directed speed and the grid it will observe before exchange.
            if let Some(rule) = population.chemotaxis {
                // Inactive slots cannot satisfy a gradient dependency.
                ensure!(
                    (0.0..=width).contains(&rule.movement_um)
                        && fields.get(rule.field_index).is_some_and(Option::is_some),
                    "invalid chemotaxis settings for population {index}"
                );
            }
            // Validate attack settings before the scheduler can query neighbors.
            if let Some(rule) = &population.interaction {
                // Target slots refer to this same declaration list.
                ensure!(
                    (0.01..=width).contains(&rule.radius_um)
                        && (0.0..=1.0).contains(&rule.kill_probability)
                        && rule
                            .target_populations
                            .iter()
                            .all(|id| id.index() < populations.len()),
                    "invalid interaction for population {index}"
                );
            }
            // Validate dependencies and per-step scalar values before any state is seeded.
            for rule in &population.field_rules {
                // Inactive slots retain their ID but cannot fulfill a field dependency.
                ensure!(
                    fields.get(rule.field_index).is_some_and(Option::is_some),
                    "population {index} references unavailable scalar field {}",
                    rule.field_index
                );
                // Preserve optional thresholds and enforce nonnegative physical concentrations.
                ensure!(
                    [
                        Some(rule.consume_um_per_step),
                        Some(rule.secrete_um_per_step),
                        rule.arrest_below_um,
                        rule.die_below_um
                    ]
                    .into_iter()
                    .flatten()
                    .all(|value| (0.0..=f64::MAX).contains(&value)),
                    "invalid scalar field rule for population {index}"
                );
            }
        }
        // Construct the world only after cross-input validation succeeds.
        let mut world = Self::new(bounds_um, seed, populations, fields)?;
        // The validated policy is fixed for this run.
        world.spherical_mechanics = mechanics;
        // Expose cells and fields together at the initialized boundary.
        Ok(world)
    }

    /// Initialize step zero from validated populations and field grids. Supply field slots in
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
        })
    }

    /// Select the spherical force solver when building a world for a run.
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
            .context("step index overflow")?;
        // Publish neither a new index nor a snapshot if the transition is rejected.
        self.colony.step_with_mechanics(
            &mut self.fields,
            self.spherical_mechanics,
            &mut observe,
        )?;
        // Readers use this index to associate both cell and field snapshots with time.
        self.step_index = next;
        // Report success only after the state and index refer to the same step.
        Ok(())
    }
}
