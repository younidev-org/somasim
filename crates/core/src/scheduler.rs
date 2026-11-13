//! Ordered simulation phases. The runtime samples state after a completed step.

use super::{
    Cell, CellState, Colony, MAX_CELLS, OxygenGrid, confine, sample_ball, sample_direction,
    sphere_volume,
};
use anyhow::{Result, ensure};

impl Colony {
    /// Evaluate cell responses, commit lifecycle changes, then advance contact and fields.
    pub fn step(&mut self, mut oxygen: Option<&mut OxygenGrid>) -> Result<()> {
        let mut rng = self.rng.clone();
        let killed = self.killed_cells(&mut rng);
        let states = if oxygen.is_some() || !killed.is_empty() {
            self.cells
                .iter()
                .enumerate()
                .map(|(index, cell)| {
                    if killed.get(index) == Some(&true) {
                        return CellState::Killed;
                    }
                    let rule = self.rules[cell.population].oxygen.zip(oxygen.as_ref());
                    match rule {
                        Some((rule, field)) => rule.response(field.sample(cell.position_um)),
                        None if oxygen.is_none() && cell.arrested => CellState::Arrested,
                        None => CellState::Growing,
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        self.check_capacity(&states)?;
        self.rng = rng;
        self.apply_cell_states(states, oxygen.as_deref_mut());
        self.move_grow_and_divide();
        for cell in &mut self.cells {
            confine(cell, self.bounds_um);
        }
        self.relax_contacts();
        if let Some(field) = oxygen {
            field.advance();
        }
        Ok(())
    }

    fn check_capacity(&self, states: &[CellState]) -> Result<()> {
        let existing = self.cells.len();
        if existing > MAX_CELLS / 2 {
            // Check capacity before changing agents, oxygen, or RNG state.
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

    fn apply_cell_states(&mut self, states: Vec<CellState>, mut oxygen: Option<&mut OxygenGrid>) {
        if !states.is_empty() {
            let mut states = states.into_iter();
            self.cells.retain_mut(|cell| {
                let state = states.next().expect("one state per existing cell");
                if state == CellState::Killed {
                    return false;
                }
                if let Some((rule, field)) = self.rules[cell.population]
                    .oxygen
                    .zip(oxygen.as_deref_mut())
                {
                    field.consume(cell.position_um, rule.consume_um_per_step);
                }
                cell.arrested = state == CellState::Arrested;
                state != CellState::Dead
            });
        }
    }

    fn move_grow_and_divide(&mut self) {
        let max_volume = sphere_volume(self.bounds_um[1] - self.bounds_um[0]);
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
