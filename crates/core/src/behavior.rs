//! Configured cell rules and field-dependent outcomes.
//!
//! Resolve configuration once so the step loop can use indices and share
//! parameters across parents and daughters. Evaluation stages decisions
//! against the starting state for the scheduler to commit in order.

use super::{
    Cell, ScalarField,
    environment::spatial::SpatialGrid,
    state::agent::{displacement, sphere_volume},
};
use rand::{RngExt, rngs::SmallRng};

/// Declaration-order population slot, shared by rules and cells for the entire run.
/// A distinct type prevents confusing population slots with agent or field indices.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PopulationId(usize);

impl PopulationId {
    /// Wrap a population declaration index supplied by the caller. Build it from the same
    /// declaration list used to initialize the colony because the wrapper distinguishes
    /// namespaces but carries no bounds information.
    pub fn from_index(index: usize) -> Self {
        Self(index)
    }

    /// Recover the declaration slot for array access or export. Use the original population
    /// order because the slot represents a population for the life of the run.
    pub fn index(self) -> usize {
        self.0
    }
}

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

/// Per-step chance to kill each neighboring cell from the resolved target populations.
#[derive(Clone)]
pub struct InteractionRule {
    pub target_populations: Vec<PopulationId>,
    pub radius_um: f64,
    pub kill_probability: f64,
}

/// Per-step exchanges and response thresholds for a resolved scalar field.
///
/// Exchange values are concentration changes in µM per step at the sampled
/// node. Thresholds use µM and apply to the concentration before exchange.
#[derive(Clone, Copy)]
pub struct FieldRule {
    pub field_index: usize,
    pub consume_um_per_step: f64,
    pub secrete_um_per_step: f64,
    pub arrest_below_um: Option<f64>,
    pub die_below_um: Option<f64>,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum CellState {
    Growing,
    Arrested,
    Dead,   // A field response allows the cell's final exchange.
    Killed, // A local interaction removes the cell before exchange.
}

impl FieldRule {
    /// Classify one field observation against its configured thresholds in micromolar. Strict
    /// comparisons allow equality, and death takes precedence over arrest for the same
    /// observation.
    pub(super) fn response(self, concentration: f64) -> CellState {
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

pub(super) struct Rules {
    pub(super) movement_um: f64,
    pub(super) per_step: f64,
    pub(super) division_volume: Option<f64>,
    pub(super) field_rules: Vec<FieldRule>,
    pub(super) interaction: Option<InteractionRule>,
}

impl Rules {
    /// Resolve the settings reused by all cells in one population. Convert the diameter
    /// threshold into volume once and drop inactive attacks so the scheduler can avoid
    /// unnecessary neighbor work.
    pub(super) fn from_population(population: &Population) -> Self {
        Self {
            movement_um: population.movement_um,
            per_step: population.growth_um3_per_step,
            // Compare against the same volume used for growth and daughter allocation.
            division_volume: population.divide_at_um.map(sphere_volume),
            field_rules: population.field_rules.clone(),
            interaction: population
                .interaction
                .as_ref()
                .filter(|rule| rule.kill_probability > 0.0 && !rule.target_populations.is_empty())
                .cloned(),
        }
    }
}

/// Evaluate attacks against the starting colony and consume draws on the caller’s trial RNG.
/// Return marks indexed by original storage slot so all starting attackers can act before
/// removals change the array.
pub(super) fn killed_cells(cells: &[Cell], rules: &[Rules], rng: &mut SmallRng) -> Vec<bool> {
    let max_radius = cells
        .iter()
        .filter_map(|cell| rules[cell.population.index()].interaction.as_ref())
        .map(|rule| rule.radius_um)
        .fold(0.0, f64::max);
    if max_radius <= 0.0 {
        return Vec::new();
    }
    let grid = SpatialGrid::new(cells.iter().map(|cell| cell.position_um), max_radius);
    let mut killed = vec![false; cells.len()];
    for (i, attacker) in cells.iter().enumerate() {
        let Some(rule) = &rules[attacker.population.index()].interaction else {
            continue;
        };
        let radius_squared = rule.radius_um * rule.radius_um;
        for j in grid.candidates(i) {
            let target = &cells[j];
            // Skip marked targets so a successful attack ends draws for that target.
            if j != i
                && !killed[j]
                && rule.target_populations.contains(&target.population)
                && displacement(attacker, target).norm_squared() < radius_squared
                && rng.random::<f64>() < rule.kill_probability
            {
                killed[j] = true;
            }
        }
    }
    killed
}

/// Stage cell fates against the same pre-exchange concentrations. Reuse starting-slot order to
/// apply each outcome to its source cell, and return an empty vector when both fields and kill
/// marks are absent so the scheduler can skip the pass.
pub(super) fn observe_fates(
    cells: &[Cell],
    rules: &[Rules],
    fields: &[Option<ScalarField>],
    killed: &[bool],
) -> Vec<CellState> {
    if !fields.is_empty() || !killed.is_empty() {
        cells
            .iter()
            .enumerate()
            .map(|(index, cell)| {
                if killed.get(index) == Some(&true) {
                    return CellState::Killed;
                }
                let mut state = CellState::Growing;
                for rule in &rules[cell.population.index()].field_rules {
                    let field = fields[rule.field_index]
                        .as_ref()
                        .expect("available scalar field");
                    match rule.response(field.sample(cell.position_um)) {
                        CellState::Dead => return CellState::Dead,
                        CellState::Arrested => state = CellState::Arrested,
                        _ => {}
                    }
                }
                state
            })
            .collect()
    } else {
        Vec::new()
    }
}
