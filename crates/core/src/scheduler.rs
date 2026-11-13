//! Ordered simulation phases for the deterministic world transition.
//!
//! Local interactions and field responses observe the start of the step.
//! Lifecycle changes and contact then update the colony, and the field advance
//! prepares concentrations for the next step. The runtime samples the completed state.

use super::{
    Cell, CellState, Colony, MAX_CELLS, ScalarField, confine, sample_ball, sample_direction,
    sphere_volume,
};
use anyhow::{Result, ensure};

impl Colony {
    /// Evaluate cell responses, commit lifecycle changes, then advance contact and fields.
    pub fn step(&mut self, fields: &mut [Option<ScalarField>]) -> Result<()> {
        ensure!(
            self.rules
                .iter()
                .flat_map(|rule| &rule.field_rules)
                .all(|rule| fields.get(rule.field_index).is_some_and(Option::is_some)),
            "cell rule references an unavailable scalar field"
        );
        // Stage random draws so capacity rejection preserves the next draw.
        let mut rng = self.rng.clone();
        let killed = self.killed_cells(&mut rng);
        // Every response samples the same field state before any cell exchanges with it.
        // This keeps the timing of a signal independent of cell storage order.
        let states = if !fields.is_empty() || !killed.is_empty() {
            self.cells
                .iter()
                .enumerate()
                .map(|(index, cell)| {
                    if killed.get(index) == Some(&true) {
                        return CellState::Killed;
                    }
                    let mut state = CellState::Growing;
                    for rule in &self.rules[cell.population].field_rules {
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
        };
        self.check_capacity(&states)?;
        self.rng = rng;
        self.apply_cell_states(states, fields);
        self.move_grow_and_divide();
        for cell in &mut self.cells {
            confine(cell, self.bounds_um);
        }
        self.relax_contacts();
        for field in fields.iter_mut().flatten() {
            field.advance();
        }
        Ok(())
    }

    fn check_capacity(&self, states: &[CellState]) -> Result<()> {
        let existing = self.cells.len();
        if existing > MAX_CELLS / 2 {
            // Each existing cell can add at most one daughter, so only larger colonies need a projection.
            let next_count = self
                .cells
                .iter()
                .enumerate()
                .map(|(i, cell)| {
                    let rule = &self.rules[cell.population];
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

    fn apply_cell_states(&mut self, states: Vec<CellState>, fields: &mut [Option<ScalarField>]) {
        if !states.is_empty() {
            let mut states = states.into_iter();
            self.cells.retain_mut(|cell| {
                let state = states.next().expect("one state per existing cell");
                if state == CellState::Killed {
                    return false;
                }
                for rule in &self.rules[cell.population].field_rules {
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

    fn move_grow_and_divide(&mut self) {
        let max_volume = sphere_volume(self.bounds_um[1] - self.bounds_um[0]);
        // Daughters enter contact this step and run their first biological actions next step.
        let mut daughters = Vec::new();
        for cell in &mut self.cells {
            if cell.arrested {
                continue;
            }
            let rule = &self.rules[cell.population];
            if rule.movement_um > 0.0 {
                let [min, max] = self.bounds_um;
                for (position, offset) in
                    cell.position_um.iter_mut().zip(sample_ball(&mut self.rng))
                {
                    *position = (*position + offset * rule.movement_um).clamp(min, max);
                }
            }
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
                    arrested: false,
                    volume_um3: cell.volume_um3,
                });
                self.next_id += 1;
            }
        }
        self.cells.extend(daughters);
    }
}
