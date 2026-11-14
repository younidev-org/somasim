//! Resolve field fates against the pre-exchange concentrations.
//!
//! Each unmarked cell samples its configured fields at its starting center. Resolve the
//! strongest response across those observations, with field death taking precedence over
//! arrest. Interaction kill marks take priority and skip field sensing altogether. Return
//! decisions in starting-slot order so the scheduler can match them to cells before
//! compaction.
//!
//! A separate read pass gives every eligible cell the same concentration snapshot. This
//! matters when cells share a grid node and later exchanges compete for its supply. The
//! scheduler still gives a field-induced death its final exchange, while a cell marked by an
//! interaction skips exchange.

// Resolve thresholds from shared population settings.
use super::{FieldRule, Rules};
// Read only the starting cells and concentrations.
use crate::{Cell, ScalarField};

// Copy staged fates for capacity projection and compare them during commit.
#[derive(Clone, Copy, PartialEq)]
/// Per-step fate staged against the starting cell slot before lifecycle changes.
pub(crate) enum CellState {
    /// Active cell eligible for movement, growth, and division.
    Growing,
    /// Survivor that exchanges with fields and skips active behavior for this step.
    Arrested,
    /// Field-induced death committed after the cell’s final exchange.
    Dead, // A field response allows the cell's final exchange.
    /// Interaction-induced death committed before field exchange.
    Killed, // A local interaction removes the cell before exchange.
}

// Evaluate field thresholds independently of mutation and removal.
impl FieldRule {
    /// Classify one field observation against its configured thresholds in micromolar. Strict
    /// comparisons allow equality, and death takes precedence over arrest for the same
    /// observation.
    ///
    /// # Parameters
    /// - `self`: Resolved rule containing the optional thresholds for one field.
    /// - `concentration`: Pre-exchange concentration at the cell’s center in µM.
    ///
    /// # Returns
    /// The staged fate for this observation. A lethal result takes priority over arrest.
    pub(crate) fn response(self, concentration: f64) -> CellState {
        // Check the lethal threshold first so arrest cannot mask death.
        if self
            // A missing threshold disables death for this field.
            .die_below_um
            // Use a strict comparison so an exact threshold does not trigger death.
            .is_some_and(|threshold| concentration < threshold)
        {
            // Stage field death, which still permits exchange in the commit phase.
            CellState::Dead
        // Check for arrest only when this field does not cause death.
        } else if self
            // A missing threshold disables arrest for this field.
            .arrest_below_um
            // Use the same strict comparison as the death rule.
            .is_some_and(|threshold| concentration < threshold)
        {
            // Pause active behaviors while retaining the cell.
            CellState::Arrested
        } else {
            // Leave this observation neutral so another field can still change the fate.
            CellState::Growing
        }
    }
}

/// Stage cell fates against the same pre-exchange concentrations. Reuse starting-slot order to
/// apply each outcome to its source cell, and return an empty vector when both fields and kill
/// marks are absent so the scheduler can skip the pass.
///
/// # Parameters
/// - `cells`: Live cells before exchange, movement, or removal.
/// - `rules`: Resolved population rules indexed by population ID.
/// - `fields`: Starting concentrations in declaration order with every referenced slot
///   present and active.
/// - `killed`: Marks indexed by starting cell slot, or an empty slice when there were no
///   attacks.
///
/// # Returns
/// One fate per starting cell, or an empty vector when both field slots and kill marks are
/// absent.
pub(crate) fn observe_fates(
    cells: &[Cell],
    rules: &[Rules],
    fields: &[Option<ScalarField>],
    killed: &[bool],
) -> Vec<CellState> {
    // Skip the observation pass when there are neither fields nor kill marks.
    if !fields.is_empty() || !killed.is_empty() {
        // Use the original live slice before compaction or movement.
        cells
            // Keep the observation phase read-only.
            .iter()
            // Align each observation with its original slot and kill mark.
            .enumerate()
            // Compute a single staged fate for this cell.
            .map(|(index, cell)| {
                // Treat an absent mask as no staged kill.
                if killed.get(index) == Some(&true) {
                    // Give local removal priority and skip field sensing for this victim.
                    return CellState::Killed;
                }
                // Start neutral and retain arrest if any field requests it.
                let mut state = CellState::Growing;
                // Read only the fields this population has configured.
                for rule in &rules[cell.population.index()].field_rules {
                    // Resolve the declaration slot before sampling.
                    let field = fields[rule.exchange.field.0]
                        // Borrow the grid so later cells see the same pre-exchange values.
                        .as_ref()
                        // Rely on the scheduler’s field-slot check before observation.
                        .expect("available scalar field");
                    // Evaluate the concentration at the starting center.
                    match rule.response.response(field.sample(cell.position_um)) {
                        // A lethal observation wins over any previous arrest.
                        CellState::Dead => return CellState::Dead,
                        // Retain arrest while checking other fields for death.
                        CellState::Arrested => state = CellState::Arrested,
                        // A neutral response leaves the accumulated fate alone.
                        _ => {}
                    }
                }
                // Return the strongest field response for this slot.
                state
            })
            // Materialize all fates before any exchange changes the grids.
            .collect()
    } else {
        // Let the scheduler bypass fate application for a world without observations.
        Vec::new()
    }
}
