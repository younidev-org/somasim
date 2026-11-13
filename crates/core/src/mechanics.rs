//! Spherical contact and wall confinement for the current positional solver.
//!
//! This baseline corrects sphere overlap after movement and division. It has
//! no force integration or adhesion. The scheduler owns when contact runs so
//! the numerical solver can be ported independently of the lifecycle.

use super::{Cell, Colony, SpatialGrid, displacement, norm_squared, sample_direction};

impl Colony {
    pub(super) fn relax_contacts(&mut self) {
        let radii: Vec<_> = self
            .cells
            .iter()
            .map(|cell| cell.diameter_um() / 2.0)
            .collect();
        if radii.len() < 2 {
            return;
        }
        let max_diameter = 2.0 * radii.iter().copied().fold(0.0, f64::max);
        // shortcut: bounded relaxation can leave overlap in crowded domains, revisit if packing accuracy is required.
        for _ in 0..12 {
            // Corrections can move cells between buckets, so rebuild before each sweep.
            let grid =
                SpatialGrid::new(self.cells.iter().map(|cell| cell.position_um), max_diameter);
            let mut corrected = false;
            for (i, &radius_a) in radii.iter().enumerate() {
                let (left, right) = self.cells.split_at_mut(i + 1);
                let a = &mut left[i];
                for j in grid.candidates(i).filter(|&j| j > i) {
                    let b = &mut right[j - i - 1];
                    let radius_b = radii[j];
                    let delta = displacement(a, b);
                    let distance_squared = norm_squared(delta);
                    let contact_distance = radius_a + radius_b;
                    if distance_squared >= contact_distance * contact_distance {
                        continue;
                    }
                    let distance = distance_squared.sqrt();
                    let overlap = contact_distance - distance;
                    let tolerance = (0.01 * radius_a.min(radius_b)).min(0.01);
                    if overlap <= tolerance {
                        continue;
                    }
                    corrected = true;
                    let direction = if distance > 1e-12 {
                        delta.map(|component| component / distance)
                    } else {
                        // Coincident centers have no geometric direction.
                        sample_direction(&mut self.rng)
                    };
                    for (axis, direction) in direction.into_iter().enumerate() {
                        let correction = direction * overlap / 2.0;
                        a.position_um[axis] -= correction;
                        b.position_um[axis] += correction;
                    }
                    confine_center(&mut a.position_um, radius_a, self.bounds_um);
                    confine_center(&mut b.position_um, radius_b, self.bounds_um);
                }
            }
            if !corrected {
                break;
            }
        }
    }
}

pub(super) fn confine(cell: &mut Cell, bounds: [f64; 2]) {
    let radius = cell.diameter_um() / 2.0;
    confine_center(&mut cell.position_um, radius, bounds);
}

fn confine_center(position: &mut [f64; 3], radius: f64, [min, max]: [f64; 2]) {
    // Reserve room for the sphere. If it fills or exceeds the domain, center it.
    let radius = radius.min((max - min) / 2.0);
    *position = position.map(|coordinate| coordinate.clamp(min + radius, max - radius));
}
