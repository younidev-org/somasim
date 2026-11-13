//! Spherical forces, positional relaxation, and full-sphere wall confinement.
//!
//! The scheduler selects a solver after lifecycle changes. Force evaluation
//! borrows one position snapshot so pair traversal cannot observe displacement.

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
use rand::{RngExt, rngs::SmallRng};

/// Resolved settings for the spherical force phase. Supply finite validated
/// values so the phase can commit without introducing a fallible step.
// Copy the fixed settings into the scheduler without transferring world ownership.
#[derive(Clone, Copy)]
pub struct SphericalMechanics {
    /// Extension of each physical radius in µm, shared by the index and pair law.
    pub interaction_margin_um: f64,
    /// Repulsion coefficient in model force units per µm.
    pub repulsion: f64,
    /// Attraction coefficient in model force units per µm.
    pub attraction: f64,
    /// Positive step duration in minutes.
    pub time_step_min: f64,
    /// Nonnegative net force threshold in model force units.
    pub adherence: f64,
    /// Positive limit on mechanical displacement per step, in µm.
    pub max_displacement_um: f64,
}

// Publish the fixed numerical policy for reproducible run records.
impl SphericalMechanics {
    /// Version of the equation, integration, and coincident-center policy.
    pub const SOLVER_VERSION: &str = "spherical-force-v1";
    /// Separations below this threshold use the seeded fallback instead of an axis.
    pub const COINCIDENT_DISTANCE_UM: f64 = 1e-8;
    /// Absolute per-component bound of the seeded fallback, in model force units.
    pub const COINCIDENT_FORCE: f64 = 3.0;
    /// Fixed density in model mass units per µm³.
    pub const MASS_DENSITY: f64 = 1.0;
}

/// Evaluate the pinned BioDynaMo sphere law for one ordered pair. The physical radii
/// define contact and wall geometry. The inflated radii define the range of this law.
///
/// # Parameters
/// - `delta` — Reference center minus neighbor center, in µm.
/// - `radius_a` — Physical radius of the reference sphere, in µm.
/// - `radius_b` — Physical radius of the neighbor sphere, in µm.
/// - `settings` — Validated interaction range and force coefficients.
/// - `rng` — Seeded stream used only for nearly coincident centers.
///
/// # Returns
/// Force on the reference sphere in model force units. Positive signed magnitude repels.
fn pair_force(
    delta: Vector3<f64>,
    radius_a: f64,
    radius_b: f64,
    settings: SphericalMechanics,
    rng: &mut SmallRng,
) -> Vector3<f64> {
    // Use the configured shell on both spheres so the law stays symmetric.
    let a = radius_a + settings.interaction_margin_um;
    // Use the neighbor’s own radius for mixed-size contact.
    let b = radius_b + settings.interaction_margin_um;
    // Project along the line of centers only when it has a usable length.
    let distance = delta.norm();
    // Overlap is measured between interaction spheres.
    let overlap = a + b - distance;
    // The law vanishes beyond the pair-specific interaction range.
    if overlap < 0.0 {
        // Skip randomness for separated cells.
        return Vector3::zeros();
    }
    // Match the upstream threshold and bounded component distribution.
    if distance < SphericalMechanics::COINCIDENT_DISTANCE_UM {
        // Draw one vector for the pair so the integrator can apply opposite forces.
        return Vector3::from(std::array::from_fn(|_| {
            // Use independent uniform components as in the pinned implementation.
            rng.random_range(
                -SphericalMechanics::COINCIDENT_FORCE..SphericalMechanics::COINCIDENT_FORCE,
            )
        }));
    }
    // Use the reduced inflated radius in the attraction term.
    let reduced_radius = a * b / (a + b);
    // Subtract attraction from repulsion so the force can change sign in the shell.
    let magnitude =
        settings.repulsion * overlap - settings.attraction * (reduced_radius * overlap).sqrt();
    // Scale the center difference to the signed magnitude.
    delta * (magnitude / distance)
}

/// Accumulate each unordered pair once against the post-lifecycle positions.
/// Use the largest inflated diameter so even the longest interaction fits the index.
///
/// # Parameters
/// - `cells` — Confined post-lifecycle cells in stable traversal order.
/// - `settings` — Resolved settings shared by the index and pair kernel.
/// - `rng` — Seeded stream for one fallback draw per nearly coincident pair.
///
/// # Returns
/// Net force vectors in cell-slot order, in model force units.
fn net_forces(
    cells: &[Cell],
    settings: SphericalMechanics,
    rng: &mut SmallRng,
) -> Vec<Vector3<f64>> {
    // Start with no mechanical contribution for isolated cells.
    let mut forces = vec![Vector3::zeros(); cells.len()];
    // Avoid constructing buckets when no pairs exist.
    if cells.len() < 2 {
        // Preserve one force slot per cell even when empty or isolated.
        return forces;
    }
    // Cache radii for pair evaluation and the conservative grid width.
    let radii: Vec<_> = cells.iter().map(|cell| cell.diameter_um() / 2.0).collect();
    // Inflate the largest physical radius by the same amount used by the pair law.
    let width = 2.0 * (radii.iter().copied().fold(0.0, f64::max) + settings.interaction_margin_um);
    // Capture candidate locations before any displacement is applied.
    let grid = SpatialGrid::new(cells.iter().map(|cell| cell.position_um), width);
    // Keep pair order independent of hash iteration to preserve fallback draws.
    for (i, cell) in cells.iter().enumerate() {
        // Visit only later slots so each unordered pair contributes once.
        for j in grid.candidates(i).filter(|&j| j > i) {
            // The kernel applies the exact mixed-radius cutoff.
            let force = pair_force(
                displacement(&cells[j], cell),
                radii[i],
                radii[j],
                settings,
                rng,
            );
            // Add the force on the reference sphere.
            forces[i] += force;
            // Apply its reaction to the neighbor, including for a coincident pair.
            forces[j] -= force;
        }
    }
    // Publish the completed accumulation for the separate displacement pass.
    forces
}

/// Integrate net force after active movement, growth, and division. A cell can
/// move mechanically even when arrested. Apply the cap before wall confinement.
///
/// # Parameters
/// - `cells` — Mutable cells at the post-lifecycle phase boundary.
/// - `bounds_um` — Inclusive cubic bounds in µm.
/// - `settings` — Validated timestep, adherence, and displacement cap.
/// - `rng` — Run random stream for nearly coincident pairs.
///
/// # Returns
/// Updates positions in place without changing volume, identity, or traversal order.
pub(crate) fn integrate_forces(
    cells: &mut [Cell],
    bounds_um: [f64; 2],
    settings: SphericalMechanics,
    rng: &mut SmallRng,
) {
    // Finish all pair reads before mutating the first cell center.
    let forces = net_forces(cells, settings, rng);
    // Apply each net vector to the cell slot that produced it.
    for (cell, force) in cells.iter_mut().zip(forces) {
        // Adherence is a threshold on the combined force, not on individual pairs.
        let magnitude = force.norm();
        // Equality does not break adherence, matching the upstream comparison.
        if magnitude > settings.adherence {
            // Use model mass from current cell volume so daughters use their new mass.
            let mass = SphericalMechanics::MASS_DENSITY * cell.volume_um3;
            // Limit the norm of the mechanical displacement while preserving its direction.
            let distance = (magnitude / mass * settings.time_step_min)
                // Clamp even when a very large timestep would overflow the uncapped distance.
                .min(settings.max_displacement_um);
            // Normalize before scaling so the cap is applied along the net force.
            let offset = (force / magnitude) * distance;
            // Apply the result to the center from which the forces were evaluated.
            cell.position_um = (Vector3::from(cell.position_um) + offset).into();
            // Keep the entire sphere inside the cube after mechanical movement.
            confine(cell, bounds_um);
        }
    }
}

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

// Keep isolated force tests outside production source while allowing access to the pair law.
#[cfg(test)]
#[path = "../../tests/unit/mechanics.rs"]
mod tests;
