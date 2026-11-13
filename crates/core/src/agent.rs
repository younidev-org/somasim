//! Cell state, stable identity, and spherical geometry.

use std::f64::consts::PI;

/// A cell ID survives growth and identifies the retained parent after division.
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
