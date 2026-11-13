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
    /// Seed a colony from resolved, validated model parameters.
    ///
    /// Keep declaration order for rule lookup and seeded traversal, including
    /// populations whose initial count is zero.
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

    pub fn cells(&self) -> &[Cell] {
        &self.agents.cells
    }

    /// Run the same transition as [crate::World], with caller-owned field slots.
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
