//! Configured cell rules and field-dependent outcomes.
//!
//! Each population shares one set of resolved rules. Field and population indices
//! bind those rules to the model declarations before simulation starts.

/// Per-step chance to kill each neighboring cell from the resolved target populations.
#[derive(Clone)]
pub struct InteractionRule {
    pub target_populations: Vec<usize>,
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
