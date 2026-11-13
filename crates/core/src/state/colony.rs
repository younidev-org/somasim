//! Holds the inputs shared by all steps. The scheduler borrows the rules so
//! individual cells need only carry a population index.

use crate::{
    Cell, MAX_CELLS, Population, PopulationId, ScalarField,
    behavior::Rules,
    environment::mechanics::confine,
    scheduler,
    state::agent::{Agents, sample_ball, sphere_volume},
};
use anyhow::{Result, ensure};
use rand::{SeedableRng, rngs::SmallRng};

/// A seeded colony with fixed population rules and ordered live-agent storage.
///
/// Storage indices are local to a pass because removal can shift them. Use
/// [Cell::id] to track a cell across steps.
pub struct Colony {
    agents: Agents,
    rules: Vec<Rules>,
    bounds_um: [f64; 2],
    rng: SmallRng,
}

impl Colony {
    /// Seed a colony from validated population parameters and cubic bounds. Assign IDs and
    /// consume random samples in declaration order, keeping an entry for every population even
    /// when it has no founders.
    pub fn new(bounds_um: [f64; 2], seed: u32, populations: &[Population]) -> Result<Self> {
        let mut colony = Self {
            agents: Agents::new(),
            rules: Vec::new(),
            bounds_um,
            rng: SmallRng::seed_from_u64(u64::from(seed)),
        };
        for (index, population) in populations.iter().enumerate() {
            ensure!(
                colony.agents.cells.len() + population.count as usize <= MAX_CELLS,
                "Rust backend supports at most {MAX_CELLS} live cells"
            );
            colony.rules.push(Rules::from_population(population));
            for _ in 0..population.count {
                // Consume the same draw sequence for a point seed and a seed ball.
                let offset = sample_ball(&mut colony.rng);
                let mut cell = Cell {
                    id: colony.agents.next_id,
                    position_um: std::array::from_fn(|axis| {
                        population.center_um[axis] + population.radius_um * offset[axis]
                    }),
                    population: PopulationId::from_index(index),
                    arrested: false,
                    volume_um3: sphere_volume(population.diameter_um),
                };
                confine(&mut cell, bounds_um);
                colony.agents.cells.push(cell);
                colony.agents.next_id += 1;
            }
        }
        Ok(colony)
    }

    /// Borrow the live cells in scheduler traversal order. Use cell IDs to track individuals
    /// across steps because removal can shift positions in this slice.
    pub fn cells(&self) -> &[Cell] {
        &self.agents.cells
    }

    /// Advance this colony with caller-owned field slots through the same scheduler used by
    /// the world. Keep slots in declaration order and use the world when cells, fields, and
    /// the completed step index need a single owner.
    pub fn step(&mut self, fields: &mut [Option<ScalarField>]) -> Result<()> {
        scheduler::step(
            &mut self.agents,
            &self.rules,
            fields,
            self.bounds_um,
            &mut self.rng,
        )
    }
}

#[cfg(test)]
#[path = "../../tests/unit/colony.rs"]
mod tests;
