//! Spherical contact and wall confinement for the current positional solver.
//!
//! The scheduler owns when contact runs so the BioDynaMo force law can replace
//! positional relaxation independently of biological rules and lifecycle timing.

use crate::{
    Cell,
    environment::spatial::SpatialGrid,
    state::agent::{displacement, sample_direction},
};
use nalgebra::Vector3;
use rand::rngs::SmallRng;

/// Correct overlaps in the post-division cell slice. Positions change as pairs are processed,
/// so rebuild buckets between sweeps. The sweep cap bounds work in crowded domains, where some
/// overlap can remain.
pub(crate) fn relax_contacts(cells: &mut [Cell], bounds_um: [f64; 2], rng: &mut SmallRng) {
    let radii: Vec<_> = cells.iter().map(|cell| cell.diameter_um() / 2.0).collect();
    if radii.len() < 2 {
        return;
    }
    // The largest diameter bounds the sum of any two radii.
    let max_diameter = 2.0 * radii.iter().copied().fold(0.0, f64::max);
    // shortcut: bounded relaxation can leave overlap in crowded domains, revisit if packing accuracy is required.
    for _ in 0..12 {
        // Corrections can move cells between buckets, so rebuild before each sweep.
        let grid = SpatialGrid::new(cells.iter().map(|cell| cell.position_um), max_diameter);
        let mut corrected = false;
        for (i, &radius_a) in radii.iter().enumerate() {
            let (left, right) = cells.split_at_mut(i + 1);
            let a = &mut left[i];
            for j in grid.candidates(i).filter(|&j| j > i) {
                let b = &mut right[j - i - 1];
                let radius_b = radii[j];
                let delta = displacement(a, b);
                let distance_squared = delta.norm_squared();
                let contact_distance = radius_a + radius_b;
                if distance_squared >= contact_distance * contact_distance {
                    continue;
                }
                let distance = distance_squared.sqrt();
                let overlap = contact_distance - distance;
                // Scale the stopping tolerance to the smaller cell so small pairs still separate.
                let tolerance = (0.01 * radius_a.min(radius_b)).min(0.01);
                if overlap <= tolerance {
                    continue;
                }
                corrected = true;
                let direction = if distance > 1e-12 {
                    delta / distance
                } else {
                    // Coincident centers have no geometric direction.
                    sample_direction(rng)
                };
                // Equal and opposite corrections preserve the pair midpoint before wall clamping.
                let correction = (direction * overlap) / 2.0;
                a.position_um = (Vector3::from(a.position_um) - correction).into();
                b.position_um = (Vector3::from(b.position_um) + correction).into();
                confine_center(&mut a.position_um, radius_a, bounds_um);
                confine_center(&mut b.position_um, radius_b, bounds_um);
            }
        }
        if !corrected {
            break;
        }
    }
}

/// Constrain one cell using its current radius and the cubic bounds. Call after seeding or
/// after growth and division because a center inside the cube can still have a sphere
/// extending through a wall.
pub(crate) fn confine(cell: &mut Cell, bounds: [f64; 2]) {
    let radius = cell.diameter_um() / 2.0;
    confine_center(&mut cell.position_um, radius, bounds);
}

/// Clamp a center using the supplied radius on each axis. Cap the effective radius at half the
/// domain width so a cell that spans the domain has a valid centered placement.
fn confine_center(position: &mut [f64; 3], radius: f64, [min, max]: [f64; 2]) {
    // Reserve room for the sphere. If it fills or exceeds the domain, center it.
    let radius = radius.min((max - min) / 2.0);
    *position = position.map(|coordinate| coordinate.clamp(min + radius, max - radius));
}
