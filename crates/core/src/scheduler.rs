//! Ordered simulation phases for the deterministic world transition.
//!
//! Local interactions and field responses observe the start of the step.
//! Lifecycle changes and contact then update the colony, and the field advance
//! prepares concentrations for the next step. The runtime samples the completed state.

use super::{
    Cell, MAX_CELLS, ScalarField,
    behavior::{CellState, Rules, killed_cells, observe_fates},
    environment::mechanics::{confine, relax_contacts},
    state::agent::{Agents, sample_ball, sample_direction, sphere_volume},
};
use anyhow::{Result, ensure};
use nalgebra::Vector3;
use rand::rngs::SmallRng;

/// Evaluate cell responses, commit lifecycle changes, then advance contact and fields.
///
/// Rules and bounds are fixed inputs. Validate field slots and project live count
/// before committing any mutation to agents, fields, or the caller's RNG.
pub(super) fn step(
    agents: &mut Agents,
    rules: &[Rules],
    fields: &mut [Option<ScalarField>],
    bounds_um: [f64; 2],
    rng: &mut SmallRng,
) -> Result<()> {
    ensure!(
        rules
            .iter()
            .flat_map(|rule| &rule.field_rules)
            .all(|rule| fields.get(rule.field_index).is_some_and(Option::is_some)),
        "cell rule references an unavailable scalar field"
    );
    // Stage random draws so capacity rejection preserves the next draw.
    let mut trial_rng = rng.clone();
    let killed = killed_cells(&agents.cells, rules, &mut trial_rng);
    let states = observe_fates(&agents.cells, rules, fields, &killed);
    check_capacity(&agents.cells, rules, &states)?;
    // Both fallible checks precede this commit. A rejected step needs no state rollback.
    *rng = trial_rng;
    apply_cell_states(&mut agents.cells, rules, states, fields);
    move_grow_and_divide(agents, rules, bounds_um, rng);
    for cell in &mut agents.cells {
        confine(cell, bounds_um);
    }
    relax_contacts(&mut agents.cells, bounds_um, rng);
    for field in fields.iter_mut().flatten() {
        field.advance();
    }
    Ok(())
}

/// Use post-fate survivor counts so deaths free capacity for same-step births.
fn check_capacity(cells: &[Cell], rules: &[Rules], states: &[CellState]) -> Result<()> {
    let existing = cells.len();
    if existing > MAX_CELLS / 2 {
        // Each existing cell can add at most one daughter, so only larger colonies need a projection.
        let next_count = cells
            .iter()
            .enumerate()
            .map(|(i, cell)| {
                let rule = &rules[cell.population.index()];
                let state = states.get(i).copied().unwrap_or(if cell.arrested {
                    CellState::Arrested
                } else {
                    CellState::Growing
                });
                match state {
                    CellState::Dead | CellState::Killed => 0,
                    CellState::Arrested => 1,
                    CellState::Growing => {
                        1 + usize::from(
                            rule.division_volume
                                .is_some_and(|limit| cell.volume_um3 + rule.per_step >= limit),
                        )
                    }
                }
            })
            .sum::<usize>();
        ensure!(
            next_count <= MAX_CELLS,
            "division would exceed the Rust backend limit of {MAX_CELLS} live cells"
        );
    }
    Ok(())
}

/// Consume one fate per original slot. Stable compaction preserves the order
/// of cell exchange and the random draws in subsequent phases.
fn apply_cell_states(
    cells: &mut Vec<Cell>,
    rules: &[Rules],
    states: Vec<CellState>,
    fields: &mut [Option<ScalarField>],
) {
    if !states.is_empty() {
        let mut states = states.into_iter();
        cells.retain_mut(|cell| {
            let state = states.next().expect("one state per existing cell");
            if state == CellState::Killed {
                return false;
            }
            for rule in &rules[cell.population.index()].field_rules {
                let field = fields[rule.field_index]
                    .as_mut()
                    .expect("available scalar field");
                field.exchange(
                    cell.position_um,
                    rule.consume_um_per_step,
                    rule.secrete_um_per_step,
                );
            }
            cell.arrested = state == CellState::Arrested;
            state != CellState::Dead
        });
    }
}

fn move_grow_and_divide(
    agents: &mut Agents,
    rules: &[Rules],
    bounds_um: [f64; 2],
    rng: &mut SmallRng,
) {
    let max_volume = sphere_volume(bounds_um[1] - bounds_um[0]);
    // Daughters enter contact this step and run their first biological actions next step.
    let mut daughters = Vec::new();
    for cell in &mut agents.cells {
        if cell.arrested {
            continue;
        }
        let rule = &rules[cell.population.index()];
        if rule.movement_um > 0.0 {
            let [min, max] = bounds_um;
            let position = Vector3::from(cell.position_um) + sample_ball(rng) * rule.movement_um;
            cell.position_um = position.map(|coordinate| coordinate.clamp(min, max)).into();
        }
        cell.volume_um3 =
            (cell.volume_um3 + rule.per_step).min(rule.division_volume.unwrap_or(max_volume));
        if rule
            .division_volume
            .is_some_and(|limit| cell.volume_um3 >= limit)
        {
            let direction = sample_direction(rng);
            cell.volume_um3 *= 0.5;
            // Equal offsets by the new radius make the equal-volume daughters tangent before walls.
            let offset = (direction * cell.diameter_um()) / 2.0;
            let center = Vector3::from(cell.position_um);
            let position_um = (center + offset).into();
            cell.position_um = (center - offset).into();
            daughters.push(Cell {
                id: agents.next_id,
                position_um,
                population: cell.population,
                arrested: false,
                volume_um3: cell.volume_um3,
            });
            agents.next_id += 1;
        }
    }
    agents.cells.extend(daughters);
}
