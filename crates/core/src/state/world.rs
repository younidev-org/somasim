//! Owns the colony, scalar fields, and the index of their last completed transition.

// Compose the same colony and fields used by the shared scheduler.
use crate::{Cell, Colony, Population, ScalarField, SphericalMechanics};
// Report step-index overflow before advancing the state.
use anyhow::{Context, Result};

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
    /// Initialize step zero from validated populations and field grids. Supply field slots in
    /// declaration order so cell rules and the runtime resolve the same grid indices.
    ///
    /// # Parameters
    /// - `bounds_um` — Inclusive lower and upper cubic wall coordinates in µm.
    /// - `seed` — Seed for founder placement and the run’s random stream.
    /// - `populations` — Validated population declarations in population ID order.
    /// - `fields` — Owned field slots in declaration order. Preserve empty slots for inactive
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
    /// - `self` — Initialized world.
    /// - `settings` — Validated force integration settings for the experiment.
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
    /// - `self` — World whose completed state is being observed.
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
    /// - `self` — World to observe at the current completed boundary.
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
    /// - `self` — World at its current completed boundary.
    /// - `id` — Run-local stable cell ID.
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
    /// - `self` — World to observe at the current completed boundary.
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
    /// - `self` — World whose colony, fields, random stream, and completed index advance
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
    /// - `self` — World to advance from its last completed state.
    /// - `observe` — Callback receiving completed phases and their elapsed durations.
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
