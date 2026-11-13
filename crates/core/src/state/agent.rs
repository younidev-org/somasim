//! Ordered live-agent storage, stable identity, and spherical geometry.
//!
//! Geometry operations use stack-allocated nalgebra vectors. Public cell
//! coordinates remain arrays so the runtime can consume them directly.

use crate::PopulationId;
use nalgebra::Vector3;
use rand::{RngExt, rngs::SmallRng};
use std::f64::consts::PI;

/// Live agent state with an identity independent of its storage slot.
///
/// A cell ID survives growth and identifies the retained parent after division.
/// Volume is the state used for growth and equal division. Geometry and export
/// derive diameter from it so both use the same size.
pub struct Cell {
    pub id: u64,
    pub position_um: [f64; 3],
    pub population: PopulationId,
    pub arrested: bool,
    pub(crate) volume_um3: f64,
}

impl Cell {
    pub fn diameter_um(&self) -> f64 {
        (self.volume_um3 / (PI / 6.0)).cbrt()
    }
}

pub(crate) fn sphere_volume(diameter: f64) -> f64 {
    (PI / 6.0) * diameter.powi(3)
}

/// Keep cells contiguous for ordered sweeps. An index is valid only until the
/// next removal or insertion, so exported observations use monotonic IDs.
pub(crate) struct Agents {
    pub(crate) cells: Vec<Cell>,
    pub(crate) next_id: u64,
}

impl Agents {
    pub(crate) fn new() -> Self {
        Self {
            cells: Vec::new(),
            next_id: 1,
        }
    }
}

/// Point from the first center toward the second so contact can subtract the
/// correction from the first cell and add it to the second.
pub(crate) fn displacement(from: &Cell, to: &Cell) -> Vector3<f64> {
    Vector3::from(to.position_um) - Vector3::from(from.position_um)
}

/// Reject cube points outside the unit ball to sample movement without favoring
/// any axis. Draw coordinates in x, y, z order for seeded replay.
pub(crate) fn sample_ball(rng: &mut SmallRng) -> Vector3<f64> {
    loop {
        let vector = Vector3::new(
            rng.random_range(-1.0..1.0),
            rng.random_range(-1.0..1.0),
            rng.random_range(-1.0..1.0),
        );
        if vector.norm() <= 1.0 {
            return vector;
        }
    }
}

/// Normalize away from zero so division and coincident contacts have a unit axis.
pub(crate) fn sample_direction(rng: &mut SmallRng) -> Vector3<f64> {
    loop {
        let vector = sample_ball(rng);
        let length = vector.norm();
        if length > 1e-12 {
            return vector / length;
        }
    }
}
