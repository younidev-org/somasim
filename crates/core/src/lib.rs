//! Deterministic, single-threaded spherical cell growth, division, and contact in micrometers.

use anyhow::{Result, ensure};
use rand::{RngExt, SeedableRng, rngs::SmallRng};
use std::f64::consts::PI;

/// R1 uses all-pairs contact. Bound its work before creating any new cells.
// shortcut: 1,024 live cells, add spatial indexing for larger colonies.
pub const MAX_CELLS: usize = 1024;
pub const VERSION: &str = concat!("somasim-rust-", env!("CARGO_PKG_VERSION"));

/// Resolved seed geometry and volume rules for one population.
pub struct Population {
    pub count: u32,
    pub center_um: [f64; 3],
    pub radius_um: f64,
    pub diameter_um: f64,
    pub growth_um3_per_step: f64,
    pub divide_at_um: Option<f64>,
}

/// A cell ID survives growth and identifies the retained parent after division.
pub struct Cell {
    pub id: u64,
    pub position_um: [f64; 3],
    pub population: usize,
    volume_um3: f64,
}

impl Cell {
    pub fn diameter_um(&self) -> f64 {
        (self.volume_um3 / (PI / 6.0)).cbrt()
    }
}

struct Growth {
    per_step: f64,
    division_volume: Option<f64>,
}

/// Owns the simulation state and RNG. Runtime code owns stepping cadence and output.
pub struct Colony {
    cells: Vec<Cell>,
    growth: Vec<Growth>,
    bounds_um: [f64; 2],
    rng: SmallRng,
    next_id: u64,
}

impl Colony {
    /// Seed a colony from resolved, validated model parameters.
    pub fn new(bounds_um: [f64; 2], seed: u32, populations: &[Population]) -> Result<Self> {
        let mut colony = Self {
            cells: Vec::new(),
            growth: Vec::new(),
            bounds_um,
            rng: SmallRng::seed_from_u64(u64::from(seed)),
            next_id: 1,
        };
        for (index, population) in populations.iter().enumerate() {
            ensure!(
                colony.cells.len() + population.count as usize <= MAX_CELLS,
                "Rust backend supports at most {MAX_CELLS} live cells"
            );
            colony.growth.push(Growth {
                per_step: population.growth_um3_per_step,
                division_volume: population.divide_at_um.map(sphere_volume),
            });
            for _ in 0..population.count {
                let offset = sample_ball(&mut colony.rng);
                let mut cell = Cell {
                    id: colony.next_id,
                    position_um: std::array::from_fn(|axis| {
                        population.center_um[axis] + population.radius_um * offset[axis]
                    }),
                    population: index,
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

    /// Grow the current generation, stage daughters, then relax spherical contacts.
    pub fn step(&mut self) -> Result<()> {
        let max_volume = sphere_volume(self.bounds_um[1] - self.bounds_um[0]);
        let existing = self.cells.len();
        if existing > MAX_CELLS / 2 {
            // Check capacity before changing parents or consuming RNG state.
            let births = self
                .cells
                .iter()
                .filter(|cell| {
                    let rule = &self.growth[cell.population];
                    rule.division_volume
                        .is_some_and(|limit| cell.volume_um3 + rule.per_step >= limit)
                })
                .count();
            ensure!(
                existing + births <= MAX_CELLS,
                "division would exceed the Rust backend limit of {MAX_CELLS} live cells"
            );
        }
        let mut daughters = Vec::new();
        for cell in &mut self.cells {
            let rule = &self.growth[cell.population];
            cell.volume_um3 =
                (cell.volume_um3 + rule.per_step).min(rule.division_volume.unwrap_or(max_volume));
            if rule
                .division_volume
                .is_some_and(|limit| cell.volume_um3 >= limit)
            {
                let direction = sample_direction(&mut self.rng);
                cell.volume_um3 *= 0.5;
                let offset = direction.map(|coordinate| coordinate * cell.diameter_um() / 2.0);
                let position_um = std::array::from_fn(|axis| cell.position_um[axis] + offset[axis]);
                for (coordinate, delta) in cell.position_um.iter_mut().zip(offset) {
                    *coordinate -= delta;
                }
                daughters.push(Cell {
                    id: self.next_id,
                    position_um,
                    population: cell.population,
                    volume_um3: cell.volume_um3,
                });
                self.next_id += 1;
            }
        }
        self.cells.extend(daughters);
        for cell in &mut self.cells {
            confine(cell, self.bounds_um);
        }
        self.relax_contacts();
        Ok(())
    }

    fn relax_contacts(&mut self) {
        let radii: Vec<_> = self
            .cells
            .iter()
            .map(|cell| cell.diameter_um() / 2.0)
            .collect();
        // shortcut: bounded relaxation leaves residual overlap in crowded domains, revisit for spheroids.
        for _ in 0..12 {
            let mut corrected = false;
            for i in 0..self.cells.len() {
                let (left, right) = self.cells.split_at_mut(i + 1);
                let a = &mut left[i];
                for (b, radius_b) in right.iter_mut().zip(&radii[i + 1..]) {
                    let delta =
                        std::array::from_fn(|axis| b.position_um[axis] - a.position_um[axis]);
                    let distance = norm(delta);
                    let overlap = radii[i] + radius_b - distance;
                    let tolerance = (0.01 * radii[i].min(*radius_b)).min(0.01);
                    if overlap <= tolerance {
                        continue;
                    }
                    corrected = true;
                    let direction = if distance > 1e-12 {
                        delta.map(|component| component / distance)
                    } else {
                        sample_direction(&mut self.rng)
                    };
                    for (axis, direction) in direction.into_iter().enumerate() {
                        let correction = direction * overlap / 2.0;
                        a.position_um[axis] -= correction;
                        b.position_um[axis] += correction;
                    }
                    confine(a, self.bounds_um);
                    confine(b, self.bounds_um);
                }
            }
            if !corrected {
                break;
            }
        }
    }
}

fn confine(cell: &mut Cell, [min, max]: [f64; 2]) {
    let radius = (cell.diameter_um() / 2.0).min((max - min) / 2.0);
    cell.position_um = cell
        .position_um
        .map(|coordinate| coordinate.clamp(min + radius, max - radius));
}

fn sphere_volume(diameter: f64) -> f64 {
    (PI / 6.0) * diameter.powi(3)
}

fn norm(vector: [f64; 3]) -> f64 {
    vector.iter().map(|value| value * value).sum::<f64>().sqrt()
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
mod tests {
    use super::*;

    fn population(count: u32) -> Population {
        Population {
            count,
            center_um: [0.0; 3],
            radius_um: 0.0,
            diameter_um: 8.0,
            growth_um3_per_step: 0.0,
            divide_at_um: None,
        }
    }

    fn distance(a: &Cell, b: &Cell) -> f64 {
        norm(std::array::from_fn(|axis| {
            a.position_um[axis] - b.position_um[axis]
        }))
    }

    #[test]
    fn coincident_pair_separates_symmetrically() {
        let mut colony = Colony::new([-80.0, 80.0], 42, &[population(2)]).unwrap();
        colony.step().unwrap();
        let [a, b] = colony.cells() else {
            panic!("expected two cells")
        };
        assert!((distance(a, b) - 8.0).abs() < 1e-10);
        assert_eq!(a.position_um, b.position_um.map(|value| -value));
    }

    #[test]
    fn minimum_size_coincident_cells_separate() {
        let mut rules = population(2);
        rules.diameter_um = 0.01;
        let mut colony = Colony::new([-80.0, 80.0], 42, &[rules]).unwrap();
        colony.step().unwrap();
        let [a, b] = colony.cells() else {
            panic!("expected two cells")
        };
        assert!((distance(a, b) - 0.01).abs() < 1e-10);
    }

    #[test]
    fn division_conserves_volume_and_stages_one_daughter() {
        let mut rules = population(1);
        rules.divide_at_um = Some(8.0);
        let mut colony = Colony::new([-80.0, 80.0], 42, &[rules]).unwrap();
        let volume = colony.cells()[0].volume_um3;
        colony.step().unwrap();
        let [a, b] = colony.cells() else {
            panic!("expected two cells")
        };
        assert_eq!([a.id, b.id], [1, 2]);
        assert!((a.volume_um3 + b.volume_um3 - volume).abs() < 1e-10);
        assert!(distance(a, b) + 1e-10 >= a.diameter_um());
    }

    #[test]
    fn dense_contact_limits_overlap_and_keeps_cells_inside() {
        let mut rules = population(16);
        rules.center_um = [80.0; 3];
        let mut colony = Colony::new([-80.0, 80.0], 42, &[rules]).unwrap();
        for _ in 0..4 {
            colony.step().unwrap();
        }
        for (index, a) in colony.cells().iter().enumerate() {
            assert!(
                a.position_um
                    .iter()
                    .all(|coordinate| (-76.0..=76.0).contains(coordinate))
            );
            for b in &colony.cells()[index + 1..] {
                assert!(
                    distance(a, b) >= 7.9,
                    "pair {}-{} separated by {}",
                    a.id,
                    b.id,
                    distance(a, b)
                );
            }
        }
    }

    #[test]
    fn empty_colony_can_step() {
        let mut colony = Colony::new([-80.0, 80.0], 42, &[]).unwrap();
        colony.step().unwrap();
        assert!(colony.cells().is_empty());
    }

    #[test]
    fn cell_limit_leaves_the_previous_generation_intact() {
        let mut rules = population((MAX_CELLS / 2 + 1) as u32);
        rules.divide_at_um = Some(8.0);
        let mut colony = Colony::new([-80.0, 80.0], 42, &[rules]).unwrap();
        let volume = colony.cells()[0].volume_um3;
        assert!(colony.step().is_err());
        assert_eq!(colony.cells().len(), MAX_CELLS / 2 + 1);
        assert_eq!(colony.cells()[0].volume_um3, volume);
        assert_eq!(colony.cells()[0].position_um, [0.0; 3]);
        assert_eq!(colony.next_id, (MAX_CELLS / 2 + 2) as u64);
    }
}
