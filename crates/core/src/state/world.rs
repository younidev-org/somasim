//! Owns the colony, scalar fields, and the index of their last completed transition.

use crate::{Cell, Colony, Population, ScalarField};
use anyhow::{Context, Result};

/// Owns both sides of the cell–field exchange so the runtime reads matching
/// cells, concentrations, and time from a single completed transition.
pub struct World {
    colony: Colony,
    fields: Vec<Option<ScalarField>>,
    step_index: u32,
}

impl World {
    /// Initialize step zero from validated populations and field grids. Supply field slots in
    /// declaration order so cell rules and the runtime resolve the same grid indices.
    pub fn new(
        bounds_um: [f64; 2],
        seed: u32,
        populations: &[Population],
        fields: Vec<Option<ScalarField>>,
    ) -> Result<Self> {
        Ok(Self {
            colony: Colony::new(bounds_um, seed, populations)?,
            fields,
            step_index: 0,
        })
    }

    /// Return the number of completed transitions. Use it with the configured time step to
    /// timestamp snapshots, including the initialized world at step zero.
    pub fn step_index(&self) -> u32 {
        self.step_index
    }

    /// Borrow the live cells at the current completed boundary. Read the field slots and step
    /// index from the same world before advancing it to build a consistent snapshot.
    pub fn cells(&self) -> &[Cell] {
        self.colony.cells()
    }

    /// Borrow field slots at the current completed boundary. Empty slots preserve declaration
    /// indices so inactive fields cannot shift the targets of rules or exports.
    pub fn fields(&self) -> &[Option<ScalarField>] {
        &self.fields
    }

    /// Advance one completed transition and publish the next index after the scheduler
    /// succeeds. Overflow or scheduler rejection leaves the preceding completed state
    /// available for inspection.
    pub fn step(&mut self) -> Result<()> {
        // Reject index overflow before the scheduler can commit any effects.
        let next = self
            .step_index
            .checked_add(1)
            .context("step index overflow")?;
        self.colony.step(&mut self.fields)?;
        // Readers use this index to associate both cell and field snapshots with time.
        self.step_index = next;
        Ok(())
    }
}
