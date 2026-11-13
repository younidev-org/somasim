//! Spherical contact and wall confinement for the current positional solver.
//!
//! The scheduler owns when contact runs so the BioDynaMo force law can replace
//! positional relaxation independently of biological rules and lifecycle timing.

// Share the live-cell representation and numerical helpers with the rest of the engine.
use crate::{
    // Read each cell’s size and adjust its center during contact.
    Cell,
    // Limit each sweep to nearby candidate pairs.
    environment::spatial::SpatialGrid,
    // Use shared center geometry and the run’s seeded fallback direction.
    state::agent::{displacement, sample_direction},
};
// Apply equal and opposite three-dimensional position corrections.
use nalgebra::Vector3;
// Continue the run’s random stream when a pair has no usable axis.
use rand::rngs::SmallRng;

/// Correct overlaps in the post-division cell slice. Positions change as pairs are processed,
/// so rebuild buckets between sweeps. The sweep cap bounds work in crowded domains, where some
/// overlap can remain.
///
/// # Parameters
/// - `cells` — Mutable post-division cells in traversal order.
/// - `bounds_um` — Lower and upper cubic wall coordinates in µm.
/// - `rng` — Run stream used to select a direction when centers are nearly coincident.
///
/// # Returns
/// Adjusts centers in place. The bounded sweep count can leave residual overlap in crowded
/// domains.
pub(crate) fn relax_contacts(cells: &mut [Cell], bounds_um: [f64; 2], rng: &mut SmallRng) {
    // Cache post-growth radii because contact moves centers without changing volume.
    let radii: Vec<_> = cells.iter().map(|cell| cell.diameter_um() / 2.0).collect();
    // A pairwise pass needs at least two cells.
    if radii.len() < 2 {
        // Skip index construction when contact cannot move anything.
        return;
    }
    // The largest diameter bounds the sum of any two radii.
    let max_diameter = 2.0 * radii.iter().copied().fold(0.0, f64::max);
    // shortcut: bounded relaxation can leave overlap in crowded domains, revisit if packing accuracy is required.
    // Bound work per step even if a crowded arrangement cannot fully settle.
    for _ in 0..12 {
        // Corrections can move cells between buckets, so rebuild before each sweep.
        let grid = SpatialGrid::new(cells.iter().map(|cell| cell.position_um), max_diameter);
        // Track whether this sweep found overlap above tolerance.
        let mut corrected = false;
        // Anchor pair traversal to the stable storage order.
        for (i, &radius_a) in radii.iter().enumerate() {
            // Borrow the anchor and all later cells as disjoint mutable slices.
            let (left, right) = cells.split_at_mut(i + 1);
            // Keep the anchor live across pair corrections so each pair sees its current center.
            let a = &mut left[i];
            // Process each unordered candidate pair once per sweep.
            for j in grid.candidates(i).filter(|&j| j > i) {
                // Translate the global candidate slot into the suffix slice.
                let b = &mut right[j - i - 1];
                // Recover the candidate radius from the unchanged volume cache.
                let radius_b = radii[j];
                // Use current positions, including earlier corrections in this sweep.
                let delta = displacement(a, b);
                // Avoid a square root for pairs outside contact.
                let distance_squared = delta.norm_squared();
                // Two spheres are tangent when their centers are one radius sum apart.
                let contact_distance = radius_a + radius_b;
                // Treat tangent or separated pairs as having no overlap.
                if distance_squared >= contact_distance * contact_distance {
                    // Leave both centers unchanged.
                    continue;
                }
                // Convert the accepted squared distance back to micrometers.
                let distance = distance_squared.sqrt();
                // Measure how far the centers need to separate.
                let overlap = contact_distance - distance;
                // Scale the stopping tolerance to the smaller cell so small pairs still separate.
                let tolerance = (0.01 * radius_a.min(radius_b)).min(0.01);
                // Accept tiny residual overlap to avoid repeated negligible corrections.
                if overlap <= tolerance {
                    // Keep this pair from marking the sweep as changed.
                    continue;
                }
                // Request another sweep because this pair can affect other neighbors.
                corrected = true;
                // Normalize the separation vector only when it has a usable length.
                let direction = if distance > 1e-12 {
                    // Use the line joining the centers for nondegenerate pairs.
                    delta / distance
                } else {
                    // Coincident centers have no geometric direction.
                    sample_direction(rng)
                };
                // Equal and opposite corrections preserve the pair midpoint before wall clamping.
                let correction = (direction * overlap) / 2.0;
                // Move the anchor away from the candidate.
                a.position_um = (Vector3::from(a.position_um) - correction).into();
                // Move the candidate away from the anchor by the same distance.
                b.position_um = (Vector3::from(b.position_um) + correction).into();
                // Keep the anchor sphere inside the walls after applying the correction.
                confine_center(&mut a.position_um, radius_a, bounds_um);
                // Apply the same constraint to the candidate before the next pair.
                confine_center(&mut b.position_um, radius_b, bounds_um);
            }
        }
        // A sweep with no correction has reached the solver’s stopping criterion.
        if !corrected {
            // Skip the remaining passes when positions have settled to tolerance.
            break;
        }
    }
}

/// Constrain one cell using its current radius and the cubic bounds. Call after seeding or
/// after growth and division because a center inside the cube can still have a sphere
/// extending through a wall.
///
/// # Parameters
/// - `cell` — Cell whose current radius determines wall clearance.
/// - `bounds` — Lower and upper coordinates of the cube, in µm.
///
/// # Returns
/// Updates the cell center in place.
pub(crate) fn confine(cell: &mut Cell, bounds: [f64; 2]) {
    // Derive wall clearance from the cell’s current volume.
    let radius = cell.diameter_um() / 2.0;
    // Apply the common full-sphere wall constraint.
    confine_center(&mut cell.position_um, radius, bounds);
}

/// Clamp a center using the supplied radius on each axis. Cap the effective radius at half the
/// domain width so a cell that spans the domain has a valid centered placement.
///
/// # Parameters
/// - `position` — Mutable center in [x, y, z] order, in µm.
/// - `radius` — Nonnegative sphere radius in µm.
/// - `[min, max]` — Ordered lower and upper coordinates shared by all three axes, in µm.
///
/// # Returns
/// Clamps the center in place using the effective radius margin.
fn confine_center(position: &mut [f64; 3], radius: f64, [min, max]: [f64; 2]) {
    // Reserve room for the sphere. If it fills or exceeds the domain, center it.
    let radius = radius.min((max - min) / 2.0);
    // Apply the radius margin on both faces of every axis.
    *position = position.map(|coordinate| coordinate.clamp(min + radius, max - radius));
}
