//! Resolve sphere overlaps with ordered corrections to the current centers.
//!
//! Cache radii after growth and division, then rebuild the candidate index at
//! the start of each sweep. Pairs see earlier corrections within the same
//! sweep. Keeping that order preserves the positional solver's seeded behavior,
//! including direction draws for coincident centers.
//!
//! The sweep cap bounds the cost of crowded cases. Each correction uses the
//! common full-sphere wall constraint, and some overlap can remain at the cap.

// Reapply wall clearance immediately after each pair correction.
use super::confine_center;
// Rebuild candidate buckets between sweeps and reuse seeded direction sampling.
use crate::{
    Cell,
    environment::spatial::SpatialGrid,
    math::{displacement, sample_direction},
};
// Apply equal and opposite corrections before wall clamping.
use nalgebra::Vector3;
// Borrow the committed stream for coincident centers.
use rand::rngs::SmallRng;

/// Maximum number of ordered sweeps in one transition.
pub(super) const MAX_RELAXATION_SWEEPS: usize = 12;
/// Fraction of the smaller radius allowed as residual overlap.
pub(super) const RELATIVE_OVERLAP_TOLERANCE: f64 = 0.01;
/// Upper limit on residual overlap allowed by the relative rule, in µm.
pub(super) const MAX_OVERLAP_TOLERANCE_UM: f64 = 0.01;
/// Minimum pair separation for a usable geometric direction, in µm.
pub(super) const MIN_DIRECTION_DISTANCE_UM: f64 = 1e-12;

/// Correct overlaps in the post-division cell slice. Positions change as pairs are processed,
/// so rebuild buckets between sweeps. The sweep cap bounds work in crowded domains, where some
/// overlap can remain.
///
/// # Parameters
/// - `cells`: Mutable post-division cells in traversal order.
/// - `bounds_um`: Lower and upper cubic wall coordinates in µm.
/// - `rng`: Run stream used to select a direction when centers are nearly coincident.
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
    for _ in 0..MAX_RELAXATION_SWEEPS {
        // Corrections can move cells between buckets, so rebuild before each sweep.
        let grid = SpatialGrid::new(cells.iter().map(|cell| cell.position_um), max_diameter);
        // Stop when an entire ordered sweep has no correction.
        let corrected = relax_sweep(cells, &radii, &grid, bounds_um, rng);
        // A sweep with no correction has reached the solver’s stopping criterion.
        if !corrected {
            // Skip the remaining passes when positions have settled to tolerance.
            break;
        }
    }
}

/// Apply one ordered sweep of the positional contact solver.
///
/// # Parameters
/// - `cells`: Cells in traversal order with centers in µm.
/// - `radii`: Post-growth radii in the same order, in µm.
/// - `grid`: Candidate index built at the beginning of this sweep.
/// - `bounds_um`: Cubic walls in µm.
/// - `rng`: Run stream used for coincident centers.
///
/// # Returns
/// True if any candidate was corrected.
fn relax_sweep(
    cells: &mut [Cell],
    radii: &[f64],
    grid: &SpatialGrid,
    bounds_um: [f64; 2],
    rng: &mut SmallRng,
) -> bool {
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
            // Evaluate the pair even if a prior correction already changed the sweep.
            corrected |= relax_pair(a, b, [radius_a, radius_b], bounds_um, rng);
        }
    }
    // Use this flag to avoid extra sweeps once overlaps settle.
    corrected
}

/// Correct one unordered pair using its current centers and fixed radii.
///
/// # Parameters
/// - `a`: Earlier cell in traversal order.
/// - `b`: Later cell in traversal order.
/// - `[radius_a, radius_b]`: Radii of the earlier and later cells in µm.
/// - `bounds_um`: Cubic walls in µm.
/// - `rng`: Run stream used only when the axis is degenerate.
///
/// # Returns
/// True on correction and confinement of both cells.
fn relax_pair(
    a: &mut Cell,
    b: &mut Cell,
    [radius_a, radius_b]: [f64; 2],
    bounds_um: [f64; 2],
    rng: &mut SmallRng,
) -> bool {
    // Use current positions, including earlier corrections in this sweep.
    let delta = displacement(a.position_um, b.position_um);
    // Avoid a square root for pairs outside contact.
    let distance_squared = delta.norm_squared();
    // Two spheres are tangent when their centers are one radius sum apart.
    let contact_distance = radius_a + radius_b;
    // Treat tangent or separated pairs as having no overlap.
    if distance_squared >= contact_distance * contact_distance {
        // Leave both centers unchanged.
        return false;
    }
    // Convert the accepted squared distance back to micrometers.
    let distance = distance_squared.sqrt();
    // Measure how far the centers need to separate.
    let overlap = contact_distance - distance;
    // Scale the stopping tolerance to the smaller cell so small pairs still separate.
    let tolerance =
        (RELATIVE_OVERLAP_TOLERANCE * radius_a.min(radius_b)).min(MAX_OVERLAP_TOLERANCE_UM);
    // Accept tiny residual overlap to avoid repeated negligible corrections.
    if overlap <= tolerance {
        // Keep this pair from marking the sweep as changed.
        return false;
    }
    // Normalize the separation vector only when it has a usable length.
    let direction = if distance > MIN_DIRECTION_DISTANCE_UM {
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
    // A changed pair may affect subsequent candidates.
    true
}
