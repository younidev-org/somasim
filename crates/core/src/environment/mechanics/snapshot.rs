//! Relax dense colonies using immutable centers and one destination per cell.
//!
//! Unlike an ordered pair sweep, a cell sees only the centers at the start of
//! each sweep. Averaging its pair corrections limits overcorrection in a dense
//! neighborhood. Every worker owns a different destination cell, so neither
//! a serial merge nor per-cell locks are needed.

// Share wall confinement and overlap tolerances with the ordered solver.
use super::{
    confine_center,
    relaxation::{
        MAX_OVERLAP_TOLERANCE_UM, MAX_RELAXATION_SWEEPS, MIN_DIRECTION_DISTANCE_UM,
        RELATIVE_OVERLAP_TOLERANCE,
    },
};
// Build candidate buckets from the same geometry used to calculate displacement.
use crate::{Cell, environment::spatial::SpatialGrid, math::displacement};
// Accumulate three-axis corrections before writing a cell center.
use nalgebra::Vector3;
// Derive a pair-direction key from a copy of the world stream.
use rand::{RngExt, rngs::SmallRng};
// Borrow the run pool so this solver stays within the configured worker budget.
use rayon::{ThreadPool, prelude::*};

/// Saved solver identity distinguishes this sweep from the ordered reference.
pub const VERSION: &str = "snapshot-relaxation-v1";

/// A small colony does not have enough independent contacts to amortize dispatch.
const MIN_PARALLEL_CELLS: usize = 64;

/// Geometric data shared by all cells during one sweep.
struct Geometry {
    /// Stable identities indexed by current storage slot.
    ids: Vec<u64>,
    /// Radii in µm after lifecycle changes.
    radii: Vec<f64>,
    /// Old centers in µm. Only replaced after a complete sweep.
    centers: Vec<[f64; 3]>,
    /// One seed-derived direction key shared by the sweep.
    key: u64,
}

/// Relax the post-lifecycle colony using snapshot geometry and disjoint writes.
///
/// # Parameters
/// - `cells`: Mutable destinations in stable colony order.
/// - `bounds`: Lower and upper cubic walls in µm.
/// - `rng`: Run stream observed without consuming biological draws.
/// - `pool`: Optional private workers. The inline path uses the same updates.
///
/// # Returns
/// Updates each center after all reads of that sweep's old positions are available.
pub(crate) fn relax_snapshot(
    cells: &mut [Cell],
    bounds: [f64; 2],
    rng: &SmallRng,
    pool: Option<&ThreadPool>,
) {
    // A single cell has no overlap partner.
    if cells.len() < 2 {
        return;
    }
    // Separate invariant radii and IDs from centers that change each sweep.
    let mut geometry = Geometry {
        // Preserve stable per-pair identity across sweeps and worker counts.
        ids: cells.iter().map(|cell| cell.id).collect(),
        // Radius does not change during mechanics.
        radii: cells.iter().map(|cell| cell.diameter_um() / 2.0).collect(),
        // Reuse storage for the next sweep's starting positions.
        centers: Vec::with_capacity(cells.len()),
        // Keep the seeded fallback independent of lane scheduling and future draws.
        key: rng.clone().random(),
    };
    // The maximum contact distance is twice the largest radius.
    let width = 2.0 * geometry.radii.iter().copied().fold(0.0, f64::max);
    // Keep the same sweep inline when dispatch would dominate the contact work.
    let pool = pool.filter(|_| cells.len() >= MIN_PARALLEL_CELLS);
    for sweep in 0..MAX_RELAXATION_SWEEPS {
        // Rebuild only after all previous destinations have joined.
        geometry.centers.clear();
        geometry
            .centers
            .extend(cells.iter().map(|cell| cell.position_um));
        // Refresh candidates from the frozen centers so prior corrections affect this sweep.
        let grid = SpatialGrid::new(geometry.centers.iter().copied(), width);
        // Use one destination function for both worker modes.
        let update = |(slot, cell): (usize, &mut Cell)| {
            // Reduce only a convergence flag across independent destinations.
            let (center, changed) = next_center(&geometry, &grid, slot, bounds, sweep);
            // A worker writes only this cell and never reads another destination.
            cell.position_um = center;
            changed
        };
        let changed = if let Some(pool) = pool {
            // Only a Boolean is reduced. Floating-point sums remain local to each cell.
            pool.install(|| {
                cells
                    .par_iter_mut()
                    .enumerate()
                    .map(update)
                    .reduce(|| false, |a, b| a | b)
            })
        } else {
            // Evaluate every cell even after finding an overlap.
            cells
                .iter_mut()
                .enumerate()
                .map(update)
                .fold(false, |a, b| a | b)
        };
        // Stop only when the entire sweep has no actionable overlap.
        if !changed {
            break;
        }
    }
}

/// Accumulate one cell's overlap corrections in stable neighbor order.
///
/// # Parameters
/// - `geometry`: Fixed positions, radii, and identity for this sweep.
/// - `grid`: Candidate index built from the same centers.
/// - `slot`: Destination cell slot.
/// - `bounds`: Lower and upper wall coordinates in µm.
/// - `sweep`: Sweep index used to vary deterministic coincident directions.
///
/// # Returns
/// Updated center and whether the cell had any overlap above tolerance.
///
/// # Panics
/// Panics if `slot` or a candidate index falls outside the captured geometry.
fn next_center(
    geometry: &Geometry,
    grid: &SpatialGrid,
    slot: usize,
    bounds: [f64; 2],
    sweep: usize,
) -> ([f64; 3], bool) {
    // Read the old center even when this slot is being written by the caller.
    let center = geometry.centers[slot];
    // Use the destination radius both for pair contact and wall clearance.
    let radius = geometry.radii[slot];
    // Accumulate all half-overlap corrections in fixed candidate order.
    let mut sum = Vector3::zeros();
    // Count actionable overlaps only so tangent cells do not dilute the correction.
    let mut contacts = 0;
    // Skip the destination identity before examining neighboring spheres.
    for other in grid.candidates(slot).filter(|&other| other != slot) {
        let other_radius = geometry.radii[other];
        // Two sphere centers can touch at the sum of their radii in µm.
        let contact = radius + other_radius;
        // Avoid a square root for separated or tangent spheres.
        let delta = displacement(geometry.centers[other], center);
        // Compare squared lengths before paying for a distance or direction.
        let squared = delta.norm_squared();
        if squared >= contact * contact {
            continue;
        }
        let distance = squared.sqrt();
        // Measure penetration in µm for both the tolerance and correction.
        let overlap = contact - distance;
        // Scale the tolerance by the smaller radius and enforce the absolute cap.
        let tolerance =
            (RELATIVE_OVERLAP_TOLERANCE * radius.min(other_radius)).min(MAX_OVERLAP_TOLERANCE_UM);
        if overlap <= tolerance {
            continue;
        }
        // Use the geometric outward axis when it is numerically usable.
        let direction = if distance > MIN_DIRECTION_DISTANCE_UM {
            delta / distance
        } else {
            // Resolve coincident centers without coordinating workers or taking a world draw.
            pair_axis(geometry.ids[slot], geometry.ids[other], geometry.key, sweep)
        };
        // A single contact would push each sphere by half the overlap.
        sum += direction * (overlap * 0.5);
        contacts += 1;
    }
    // Keep the exact old center when no neighbor requires correction.
    if contacts == 0 {
        return (center, false);
    }
    // Average the corrections to bound a destination's motion in dense packing.
    let mut next = (Vector3::from(center) + sum / f64::from(contacts)).into();
    // Confine the full sphere after all pair contributions are combined.
    confine_center(&mut next, radius, bounds);
    (next, true)
}

/// Choose opposite Cartesian directions for a coincident pair without shared writes or draws.
///
/// # Parameters
/// - `id`: Reference cell's stable identity.
/// - `other`: Other cell's stable identity.
/// - `key`: Seed-derived phase key.
/// - `sweep`: Current sweep index.
///
/// # Returns
/// A unit direction for this member, negated for the other member.
fn pair_axis(id: u64, other: u64, key: u64, sweep: usize) -> Vector3<f64> {
    // Mix the unordered pair and phase before selecting one of six signed axes.
    let mut bits = key ^ id.min(other).rotate_left(17) ^ id.max(other) ^ sweep as u64;
    // SplitMix64 finalizer distributes nearby stable IDs across directions.
    bits = (bits ^ (bits >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    // Map the mixed pair key to one of six signed Cartesian directions.
    let axis = ((bits ^ (bits >> 31)) % 6) as usize;
    let mut direction = Vector3::zeros();
    // Reverse the sign for the other member while keeping the same axis.
    direction[axis / 2] = if axis.is_multiple_of(2) == (id < other) {
        1.0
    } else {
        -1.0
    };
    direction
}

// Keep analytic and worker-equivalence fixtures beside the solver's other tests.
#[cfg(test)]
#[path = "../../../tests/unit/snapshot_contacts.rs"]
mod tests;
