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
    /// Create step zero from validated populations and initialized fields.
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

    /// Count completed transitions. The initial state is step zero.
    pub fn step_index(&self) -> u32 {
        self.step_index
    }

    pub fn cells(&self) -> &[Cell] {
        self.colony.cells()
    }

    /// Empty slots retain declaration indices so rules and exports share the same lookup.
    pub fn fields(&self) -> &[Option<ScalarField>] {
        &self.fields
    }

    /// Advance one transition. A rejected step leaves the last completed state available.
    pub fn step(&mut self) -> Result<()> {
        // Reject index overflow before the scheduler can commit any effects.
        let next = self
            .step_index
            .checked_add(1)
            .context("step index overflow")?;
        self.colony.step(&mut self.fields)?;
        self.step_index = next;
        Ok(())
    }
}
