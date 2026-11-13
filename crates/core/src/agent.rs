//! Cell state, stable identity, and spherical geometry.

use std::f64::consts::PI;

/// Live agent state with an identity independent of its storage slot.
///
/// A cell ID survives growth and identifies the retained parent after division.
/// Volume is the state used for growth and equal division. Geometry and export
/// derive diameter from it so both use the same size.
pub struct Cell {
    pub id: u64,
    pub position_um: [f64; 3],
    pub population: usize,
    pub arrested: bool,
    pub(super) volume_um3: f64,
}

impl Cell {
    pub fn diameter_um(&self) -> f64 {
        (self.volume_um3 / (PI / 6.0)).cbrt()
    }
}

pub(super) fn sphere_volume(diameter: f64) -> f64 {
    (PI / 6.0) * diameter.powi(3)
}
