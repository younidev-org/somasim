//! Deterministic, single-threaded spherical cells with local rules and oxygen in micrometers.

mod agent;
mod field;
mod scheduler;
mod spatial;

pub use agent::Cell;
pub use field::ScalarField;

use agent::sphere_volume;
use anyhow::{Result, ensure};
use rand::{RngExt, SeedableRng, rngs::SmallRng};
use spatial::SpatialGrid;

/// Bound the number of live agents before creating any new cells.
pub const MAX_CELLS: usize = 65_536;
pub const VERSION: &str = concat!("somasim-core-", env!("CARGO_PKG_VERSION"));

/// Resolved seed geometry and volume rules for one population.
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

/// Per-step chance to kill each neighboring cell from the resolved target populations.
#[derive(Clone)]
pub struct InteractionRule {
    pub target_populations: Vec<usize>,
    pub radius_um: f64,
    pub kill_probability: f64,
}

/// Per-step exchanges and response thresholds for a resolved scalar field.
#[derive(Clone, Copy)]
pub struct FieldRule {
    pub field_index: usize,
    pub consume_um_per_step: f64,
    pub secrete_um_per_step: f64,
    pub arrest_below_um: Option<f64>,
    pub die_below_um: Option<f64>,
}

#[derive(Clone, Copy, PartialEq)]
enum CellState {
    Growing,
    Arrested,
    Dead,
    Killed,
}

impl FieldRule {
    fn response(self, concentration: f64) -> CellState {
        if self
            .die_below_um
            .is_some_and(|threshold| concentration < threshold)
        {
            CellState::Dead
        } else if self
            .arrest_below_um
            .is_some_and(|threshold| concentration < threshold)
        {
            CellState::Arrested
        } else {
            CellState::Growing
        }
    }
}

struct Rules {
    movement_um: f64,
    per_step: f64,
    division_volume: Option<f64>,
    field_rules: Vec<FieldRule>,
    interaction: Option<InteractionRule>,
}

/// Owns the simulation state and RNG. Runtime code owns stepping cadence and output.
pub struct Colony {
    cells: Vec<Cell>,
    rules: Vec<Rules>,
    bounds_um: [f64; 2],
    rng: SmallRng,
    next_id: u64,
}

impl Colony {
    /// Seed a colony from resolved, validated model parameters.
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

    fn relax_contacts(&mut self) {
        let radii: Vec<_> = self
            .cells
            .iter()
            .map(|cell| cell.diameter_um() / 2.0)
            .collect();
        if radii.len() < 2 {
            return;
        }
        let max_diameter = 2.0 * radii.iter().copied().fold(0.0, f64::max);
        // shortcut: bounded relaxation can leave overlap in crowded domains, revisit if packing accuracy is required.
        for _ in 0..12 {
            let grid =
                SpatialGrid::new(self.cells.iter().map(|cell| cell.position_um), max_diameter);
            let mut corrected = false;
            for (i, &radius_a) in radii.iter().enumerate() {
                let (left, right) = self.cells.split_at_mut(i + 1);
                let a = &mut left[i];
                for j in grid.candidates(i).filter(|&j| j > i) {
                    let b = &mut right[j - i - 1];
                    let radius_b = radii[j];
                    let delta = displacement(a, b);
                    let distance_squared = norm_squared(delta);
                    let contact_distance = radius_a + radius_b;
                    if distance_squared >= contact_distance * contact_distance {
                        continue;
                    }
                    let distance = distance_squared.sqrt();
                    let overlap = contact_distance - distance;
                    let tolerance = (0.01 * radius_a.min(radius_b)).min(0.01);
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
                    confine_center(&mut a.position_um, radius_a, self.bounds_um);
                    confine_center(&mut b.position_um, radius_b, self.bounds_um);
                }
            }
            if !corrected {
                break;
            }
        }
    }
}

fn confine(cell: &mut Cell, bounds: [f64; 2]) {
    let radius = cell.diameter_um() / 2.0;
    confine_center(&mut cell.position_um, radius, bounds);
}

fn confine_center(position: &mut [f64; 3], radius: f64, [min, max]: [f64; 2]) {
    let radius = radius.min((max - min) / 2.0);
    *position = position.map(|coordinate| coordinate.clamp(min + radius, max - radius));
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
mod tests {
    use super::*;

    fn population(count: u32) -> Population {
        Population {
            count,
            center_um: [0.0; 3],
            radius_um: 0.0,
            diameter_um: 8.0,
            movement_um: 0.0,
            growth_um3_per_step: 0.0,
            divide_at_um: None,
            field_rules: Vec::new(),
            interaction: None,
        }
    }

    fn distance(a: &Cell, b: &Cell) -> f64 {
        norm(std::array::from_fn(|axis| {
            a.position_um[axis] - b.position_um[axis]
        }))
    }

    #[test]
    fn movement_is_seeded_and_bounded_per_step() {
        let mut rules = population(1);
        rules.movement_um = 2.0;
        let mut a = Colony::new([-80.0, 80.0], 42, &[rules]).unwrap();
        let mut rules = population(1);
        rules.movement_um = 2.0;
        let mut b = Colony::new([-80.0, 80.0], 42, &[rules]).unwrap();
        for _ in 0..8 {
            let previous = a.cells()[0].position_um;
            a.step(&mut []).unwrap();
            b.step(&mut []).unwrap();
            let position = a.cells()[0].position_um;
            assert_eq!(position, b.cells()[0].position_um);
            let displacement = norm(std::array::from_fn(|axis| position[axis] - previous[axis]));
            assert!(displacement > 0.0 && displacement <= 2.0);
        }
    }

    #[test]
    fn interactions_remove_only_targets_strictly_within_range() {
        let mut attacker = population(1);
        attacker.interaction = Some(InteractionRule {
            target_populations: vec![0, 1, 2],
            radius_um: 12.0,
            kill_probability: 1.0,
        });
        let mut near = population(1);
        near.center_um = [10.0, 0.0, 0.0];
        near.field_rules = vec![FieldRule {
            field_index: 0,
            secrete_um_per_step: 0.0,
            consume_um_per_step: 1.0,
            arrest_below_um: Some(0.0),
            die_below_um: None,
        }];
        let mut edge = population(1);
        edge.center_um = [0.0, 12.0, 0.0];
        let mut non_target = population(1);
        non_target.center_um = [-10.0, 0.0, 0.0];
        let mut colony =
            Colony::new([-80.0, 80.0], 42, &[attacker, near, edge, non_target]).unwrap();
        let oxygen = ScalarField::new([-80.0, 80.0], 5, [10.0; 2], 0.0, 0.0).unwrap();
        let mut fields = [Some(oxygen)];
        colony.step(&mut fields).unwrap();
        assert_eq!(
            colony
                .cells()
                .iter()
                .map(|cell| cell.id)
                .collect::<Vec<_>>(),
            [1, 3, 4]
        );
        assert_eq!(fields[0].as_ref().unwrap().range_um(), [10.0; 2]);
    }

    #[test]
    fn two_attackers_each_get_a_chance_to_kill_the_same_target() {
        let survives = |seed, second_probability| {
            let mut first = population(1);
            first.center_um = [9.0, 0.0, 0.0];
            first.interaction = Some(InteractionRule {
                target_populations: vec![2],
                radius_um: 10.0,
                kill_probability: 0.5,
            });
            let mut second = population(1);
            second.center_um = [-9.0, 0.0, 0.0];
            second.interaction = Some(InteractionRule {
                kill_probability: second_probability,
                ..first.interaction.clone().unwrap()
            });
            let mut colony =
                Colony::new([-80.0, 80.0], seed, &[first, second, population(1)]).unwrap();
            colony.step(&mut []).unwrap();
            colony.cells().len() == 3
        };
        assert!((1..=128).any(|seed| survives(seed, 0.0) && !survives(seed, 0.5)));
    }

    #[test]
    fn spatial_candidates_cover_brute_force_neighbors() {
        let mut rng = SmallRng::seed_from_u64(52);
        let mut positions: Vec<_> = (0..128)
            .map(|_| std::array::from_fn(|_| rng.random_range(-20.0..20.0)))
            .collect();
        positions.extend([[-0.01, 0.0, 0.0], [0.01, 0.0, 0.0]]);
        for radius in [0.05, 1.0, 7.0, 45.0] {
            let grid = SpatialGrid::new(positions.iter().copied(), radius);
            for (i, position) in positions.iter().enumerate() {
                let in_range = |j: usize| {
                    j != i
                        && norm(std::array::from_fn(|axis| {
                            position[axis] - positions[j][axis]
                        })) < radius
                };
                let expected: Vec<_> = (0..positions.len()).filter(|&j| in_range(j)).collect();
                let mut neighbors: Vec<_> = grid.candidates(i).filter(|&j| in_range(j)).collect();
                neighbors.sort_unstable();
                assert_eq!(neighbors, expected);
            }
        }
    }

    #[test]
    fn coincident_pair_separates_symmetrically() {
        let mut colony = Colony::new([-80.0, 80.0], 42, &[population(2)]).unwrap();
        colony.step(&mut []).unwrap();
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
        colony.step(&mut []).unwrap();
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
        colony.step(&mut []).unwrap();
        let [a, b] = colony.cells() else {
            panic!("expected two cells")
        };
        assert_eq!([a.id, b.id], [1, 2]);
        assert!((a.volume_um3 + b.volume_um3 - volume).abs() < 1e-10);
        assert!(distance(a, b) + 1e-10 >= a.diameter_um());
    }

    #[test]
    fn division_keeps_survivor_ids_after_removal_and_defers_daughter_growth() {
        let survivor = population(1);
        let mut victim = population(1);
        victim.field_rules = vec![FieldRule {
            field_index: 0,
            secrete_um_per_step: 0.0,
            consume_um_per_step: 0.0,
            arrest_below_um: Some(1.0),
            die_below_um: Some(1.0),
        }];
        let mut parent = population(1);
        parent.center_um = [30.0, 0.0, 0.0];
        parent.divide_at_um = Some(8.0);
        parent.growth_um3_per_step = 10.0;
        let mut colony = Colony::new([-80.0, 80.0], 42, &[survivor, victim, parent]).unwrap();
        let field = ScalarField::new([-80.0, 80.0], 5, [0.0; 2], 0.0, 0.0).unwrap();
        let mut fields = [Some(field)];
        let parent_volume = colony.cells()[2].volume_um3;

        colony.step(&mut fields).unwrap();
        let ids = |colony: &Colony| {
            colony
                .cells()
                .iter()
                .map(|cell| cell.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&colony), [1, 3, 4]);
        assert_eq!(colony.cells()[2].population, 2);
        assert_eq!(colony.cells()[2].volume_um3, parent_volume / 2.0);

        colony.step(&mut fields).unwrap();
        assert_eq!(ids(&colony), [1, 3, 4]);
        assert_eq!(colony.cells()[2].volume_um3, parent_volume / 2.0 + 10.0);
    }

    #[test]
    fn dense_contact_limits_overlap_and_keeps_cells_inside() {
        let mut rules = population(16);
        rules.center_um = [80.0; 3];
        let mut colony = Colony::new([-80.0, 80.0], 42, &[rules]).unwrap();
        for _ in 0..4 {
            colony.step(&mut []).unwrap();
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
    fn oxygen_uptake_arrests_division_and_low_oxygen_removes_cells() {
        let mut rules = population(1);
        rules.movement_um = 0.5;
        rules.divide_at_um = Some(9.0);
        rules.growth_um3_per_step = 50.0;
        rules.field_rules = vec![FieldRule {
            field_index: 0,
            secrete_um_per_step: 0.0,
            consume_um_per_step: 3.0,
            arrest_below_um: Some(6.0),
            die_below_um: Some(2.0),
        }];
        let mut colony = Colony::new([-20.0, 20.0], 42, &[rules]).unwrap();
        let oxygen = ScalarField::new([-20.0, 20.0], 5, [8.0, 40.0], 0.0, 0.0).unwrap();
        let mut fields = [Some(oxygen)];
        colony.step(&mut fields).unwrap();
        let diameter = colony.cells()[0].diameter_um();
        let position = colony.cells()[0].position_um;
        assert_ne!(position, [0.0; 3]);
        assert!(!colony.cells()[0].arrested);
        assert_eq!(fields[0].as_ref().unwrap().range_um(), [5.0, 40.0]);
        colony.step(&mut fields).unwrap();
        colony.step(&mut fields).unwrap();
        assert_eq!(colony.cells().len(), 1);
        assert!(colony.cells()[0].arrested);
        assert_eq!(colony.cells()[0].diameter_um(), diameter);
        assert_eq!(colony.cells()[0].position_um, position);
        colony.step(&mut fields).unwrap();
        assert!(colony.cells().is_empty());
    }

    #[test]
    fn empty_colony_can_step() {
        let mut colony = Colony::new([-80.0, 80.0], 42, &[]).unwrap();
        colony.step(&mut []).unwrap();
        assert!(colony.cells().is_empty());
    }

    #[test]
    fn cell_limit_leaves_the_previous_generation_intact() {
        let mut rules = population((MAX_CELLS / 2 + 1) as u32);
        rules.divide_at_um = Some(8.0);
        let mut colony = Colony::new([-80.0, 80.0], 42, &[rules]).unwrap();
        let volume = colony.cells()[0].volume_um3;
        assert!(colony.step(&mut []).is_err());
        assert_eq!(colony.cells().len(), MAX_CELLS / 2 + 1);
        assert_eq!(colony.cells()[0].volume_um3, volume);
        assert_eq!(colony.cells()[0].position_um, [0.0; 3]);
        assert_eq!(colony.next_id, (MAX_CELLS / 2 + 2) as u64);
    }
}
