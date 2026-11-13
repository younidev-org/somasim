//! Deterministic, single-threaded agent engine for spherical cells in a cubic domain.
//!
//! A [World] advances cells and scalar fields together. The scheduler decides when
//! rules observe or mutate that state. Model parsing, validation, and export live
//! outside the engine so each mechanism can be exercised with resolved inputs.

mod agent;
mod behavior;
mod field;
mod mechanics;
mod scheduler;
mod spatial;
mod world;

pub use agent::Cell;
use behavior::{CellState, Rules};
pub use behavior::{FieldRule, InteractionRule};
pub use field::ScalarField;
pub use world::World;

use agent::sphere_volume;
use anyhow::{Result, ensure};
use mechanics::confine;
use rand::{RngExt, SeedableRng, rngs::SmallRng};
use spatial::SpatialGrid;

/// Bound the number of live agents before creating any new cells.
pub const MAX_CELLS: usize = 65_536;
pub const VERSION: &str = concat!("somasim-core-", env!("CARGO_PKG_VERSION"));

/// Seed geometry and per-step rules shared by cells of one population.
///
/// The resolved population order supplies the indices used by cells and
/// interaction rules throughout a run.
pub struct Population {
    pub count: u32,
    pub center_um: [f64; 3],
    pub radius_um: f64,
    pub diameter_um: f64,
    pub movement_um: f64,
    pub growth_um3_per_step: f64,
    pub divide_at_um: Option<f64>,
    pub field_rules: Vec<FieldRule>,
    pub interaction: Option<InteractionRule>,
}

/// Owns ordered agent storage, shared population rules, and the seeded RNG.
///
/// Storage indices are local to a pass because removal can shift them. Use
/// [Cell::id] to track a cell across steps.
pub struct Colony {
    cells: Vec<Cell>,
    rules: Vec<Rules>,
    bounds_um: [f64; 2],
    rng: SmallRng,
    next_id: u64,
}

impl Colony {
    /// Seed a colony from resolved, validated model parameters.
    ///
    /// Population and cell traversal order defines which agents receive each
    /// seeded random draw.
    pub fn new(bounds_um: [f64; 2], seed: u32, populations: &[Population]) -> Result<Self> {
        let mut colony = Self {
            cells: Vec::new(),
            rules: Vec::new(),
            bounds_um,
            rng: SmallRng::seed_from_u64(u64::from(seed)),
            next_id: 1,
        };
        for (index, population) in populations.iter().enumerate() {
            ensure!(
                colony.cells.len() + population.count as usize <= MAX_CELLS,
                "Rust backend supports at most {MAX_CELLS} live cells"
            );
            colony.rules.push(Rules {
                movement_um: population.movement_um,
                per_step: population.growth_um3_per_step,
                division_volume: population.divide_at_um.map(sphere_volume),
                field_rules: population.field_rules.clone(),
                interaction: population
                    .interaction
                    .as_ref()
                    .filter(|rule| {
                        rule.kill_probability > 0.0 && !rule.target_populations.is_empty()
                    })
                    .cloned(),
            });
            for _ in 0..population.count {
                let offset = sample_ball(&mut colony.rng);
                let mut cell = Cell {
                    id: colony.next_id,
                    position_um: std::array::from_fn(|axis| {
                        population.center_um[axis] + population.radius_um * offset[axis]
                    }),
                    population: index,
                    arrested: false,
                    volume_um3: sphere_volume(population.diameter_um),
                };
                confine(&mut cell, bounds_um);
                colony.cells.push(cell);
                colony.next_id += 1;
            }
        }
        Ok(colony)
    }

    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }

    /// Mark interaction victims before removing cells so every attacker present
    /// at the start of the step can participate.
    fn killed_cells(&self, rng: &mut SmallRng) -> Vec<bool> {
        let max_radius = self
            .cells
            .iter()
            .filter_map(|cell| self.rules[cell.population].interaction.as_ref())
            .map(|rule| rule.radius_um)
            .fold(0.0, f64::max);
        if max_radius <= 0.0 {
            return Vec::new();
        }
        let grid = SpatialGrid::new(self.cells.iter().map(|cell| cell.position_um), max_radius);
        let mut killed = vec![false; self.cells.len()];
        for (i, attacker) in self.cells.iter().enumerate() {
            let Some(rule) = &self.rules[attacker.population].interaction else {
                continue;
            };
            let radius_squared = rule.radius_um * rule.radius_um;
            for j in grid.candidates(i) {
                let target = &self.cells[j];
                if j != i
                    && !killed[j]
                    && rule.target_populations.contains(&target.population)
                    && norm_squared(displacement(attacker, target)) < radius_squared
                    && rng.random::<f64>() < rule.kill_probability
                {
                    killed[j] = true;
                }
            }
        }
        killed
    }
}

fn norm(vector: [f64; 3]) -> f64 {
    norm_squared(vector).sqrt()
}

fn norm_squared([x, y, z]: [f64; 3]) -> f64 {
    x * x + y * y + z * z
}

fn displacement(from: &Cell, to: &Cell) -> [f64; 3] {
    let [ax, ay, az] = from.position_um;
    let [bx, by, bz] = to.position_um;
    [bx - ax, by - ay, bz - az]
}

fn sample_ball(rng: &mut SmallRng) -> [f64; 3] {
    loop {
        let vector = std::array::from_fn(|_| rng.random_range(-1.0..1.0));
        if norm(vector) <= 1.0 {
            return vector;
        }
    }
}

fn sample_direction(rng: &mut SmallRng) -> [f64; 3] {
    loop {
        let vector = sample_ball(rng);
        let length = norm(vector);
        if length > 1e-12 {
            return vector.map(|coordinate| coordinate / length);
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/colony.rs"]
mod tests;
