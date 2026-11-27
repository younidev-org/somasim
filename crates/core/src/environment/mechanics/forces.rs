//! Evaluate spherical pair forces and integrate the resulting displacements.
//!
//! Use post-lifecycle positions and radii to build a candidate index. The pinned
//! BioDynaMo pair law contributes forces in stable pair order. Each cell's net
//! force is available before any center moves, so a later pair sees the same
//! geometry as an earlier one.
//!
//! This separation gives the force phase an explicit input snapshot and a
//! displacement pass. The integration applies adherence, mass and time scaling,
//! and a displacement cap before clamping the full sphere to the common walls.
//! Parallel evaluation stages bounded batches of reference rows. The caller merges
//! the rows and assigns fallback draws in the same order as the sequential phase.

// Apply the same full-sphere wall rule as seeding and relaxation.
use super::confine;
// Read post-lifecycle geometry through a shared candidate index.
use crate::{Cell, environment::spatial::SpatialGrid, math::displacement};
// Accumulate equal and opposite forces as physical vectors.
use nalgebra::Vector3;
// Draw a fallback only for pairs without a geometric axis.
use rand::{RngExt, rngs::SmallRng};
// Parallel tasks produce ordered rows of independent pair results.
use rayon::{ThreadPool, prelude::*};

/// Below this population size, the ordered loop avoids the cost of dispatch.
const PARALLEL_MIN_CELLS: usize = 128;
/// Keep the staged candidate results bounded even in a dense contact neighborhood.
const STAGED_PAIR_BUDGET: usize = 262_144;
/// Keep batches large enough to amortize worker dispatch in typical sparse neighborhoods.
const MAX_BATCH_CELLS: usize = 512;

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
/// - `delta`: Reference center minus neighbor center, in µm.
/// - `radius_a`: Physical radius of the reference sphere, in µm.
/// - `radius_b`: Physical radius of the neighbor sphere, in µm.
/// - `settings`: Validated interaction range and force coefficients.
/// - `rng`: Seeded stream used only for nearly coincident centers.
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
    // Use the same geometry kernel as parallel work, with the fallback drawn inline.
    deterministic_pair(delta, radius_a, radius_b, settings).unwrap_or_else(|| coincident_force(rng))
}

/// Evaluate a pair without consuming randomness. A coincident pair is marked for ordered
/// draw assignment by the caller.
///
/// # Parameters
/// - `delta`: Reference center minus neighbor center, in µm.
/// - `radius_a`: Physical reference radius in µm.
/// - `radius_b`: Physical neighbor radius in µm.
/// - `settings`: Validated interaction range and force coefficients.
///
/// # Returns
/// Pair force, or absence when the established fallback must consume a draw.
fn deterministic_pair(
    delta: Vector3<f64>,
    radius_a: f64,
    radius_b: f64,
    settings: SphericalMechanics,
) -> Option<Vector3<f64>> {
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
        return Some(Vector3::zeros());
    }
    // Match the upstream threshold and bounded component distribution.
    if distance < SphericalMechanics::COINCIDENT_DISTANCE_UM {
        // A worker cannot consume the run-local random stream.
        return None;
    }
    // Use the reduced inflated radius in the attraction term.
    let reduced_radius = a * b / (a + b);
    // Subtract attraction from repulsion so the force can change sign in the shell.
    let magnitude =
        settings.repulsion * overlap - settings.attraction * (reduced_radius * overlap).sqrt();
    // Scale the center difference to the signed magnitude.
    Some(delta * (magnitude / distance))
}

/// Draw one fallback force in the stable order of candidate pairs.
///
/// # Parameters
/// - `rng`: Run-local stream, advanced three components per coincident pair.
///
/// # Returns
/// Bounded force vector in model force units.
fn coincident_force(rng: &mut SmallRng) -> Vector3<f64> {
    // Preserve the component order and distribution of the sequential reference.
    Vector3::from(std::array::from_fn(|_| {
        rng.random_range(
            -SphericalMechanics::COINCIDENT_FORCE..SphericalMechanics::COINCIDENT_FORCE,
        )
    }))
}

/// Accumulate each unordered pair once against the post-lifecycle positions.
/// Use the largest inflated diameter so even the longest interaction fits the index.
///
/// # Parameters
/// - `cells`: Confined post-lifecycle cells in stable traversal order.
/// - `settings`: Resolved settings shared by the index and pair kernel.
/// - `rng`: Seeded stream for one fallback draw per nearly coincident pair.
/// - `pool`: Bounded workers for independent pair geometry, when selected.
///
/// # Returns
/// Net force vectors in cell-slot order, in model force units.
fn net_forces(
    cells: &[Cell],
    settings: SphericalMechanics,
    rng: &mut SmallRng,
    pool: Option<&ThreadPool>,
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
    // Small populations keep the reference loop to avoid pool dispatch latency.
    if let Some(pool) = pool.filter(|_| cells.len() >= PARALLEL_MIN_CELLS) {
        // Cap staged pair storage by the worst-case number of neighbors in a row.
        let batch = (STAGED_PAIR_BUDGET / cells.len()).clamp(1, MAX_BATCH_CELLS);
        // Release the staged buffers before starting the next contiguous batch.
        for start in (0..cells.len()).step_by(batch) {
            // Indexed collection preserves source rows even when workers finish out of order.
            let end = (start + batch).min(cells.len());
            // Run within this run's budget and keep the live centers borrowed.
            let rows = pool.install(|| {
                (start..end)
                    // Indexed ranges retain their original order through collection.
                    .into_par_iter()
                    .map(|i| {
                        // Within a row preserve the same bucket traversal as the serial path.
                        grid.candidates(i)
                            // Later slots represent each unordered pair exactly once.
                            .filter(|&j| j > i)
                            .map(|j| {
                                // Read post-lifecycle positions before any cell moves.
                                let delta =
                                    displacement(cells[j].position_um, cells[i].position_um);
                                // Carry the neighbor slot and optional fallback marker to the merge.
                                (j, deterministic_pair(delta, radii[i], radii[j], settings))
                            })
                            .collect::<Vec<_>>()
                    })
                    .collect::<Vec<_>>()
            });
            // Merge both reference and reaction forces in sequential floating-point order.
            for (i, row) in (start..end).zip(rows) {
                for (j, force) in row {
                    // Resolve fallback draws and accumulate reactions in reference pair order.
                    let force = force.unwrap_or_else(|| coincident_force(rng));
                    forces[i] += force;
                    forces[j] -= force;
                }
            }
        }
        // Displacement needs the entire accumulated force vector.
        return forces;
    }
    // Keep pair order independent of hash iteration to preserve fallback draws.
    for (i, cell) in cells.iter().enumerate() {
        // Visit only later slots so each unordered pair contributes once.
        for j in grid.candidates(i).filter(|&j| j > i) {
            // The kernel applies the exact mixed-radius cutoff.
            let force = pair_force(
                displacement(cells[j].position_um, cell.position_um),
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
/// - `cells`: Mutable cells at the post-lifecycle phase boundary.
/// - `bounds_um`: Inclusive cubic bounds in µm.
/// - `settings`: Validated timestep, adherence, and displacement cap.
/// - `rng`: Run random stream for nearly coincident pairs.
/// - `pool`: Optional pool that evaluates immutable pair geometry.
///
/// # Returns
/// Updates positions in place without changing volume, identity, or traversal order.
pub(crate) fn integrate_forces(
    cells: &mut [Cell],
    bounds_um: [f64; 2],
    settings: SphericalMechanics,
    rng: &mut SmallRng,
    pool: Option<&ThreadPool>,
) {
    // Finish all pair reads before mutating the first cell center.
    let forces = net_forces(cells, settings, rng, pool);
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

// Keep isolated force tests outside production source while allowing access to the pair law.
#[cfg(test)]
#[path = "../../../tests/unit/mechanics.rs"]
mod tests;
