//! Share spherical geometry and seeded vector sampling across engine mechanisms.
//!
//! Use the same volume and diameter conversions for seeding, growth thresholds, contact, and
//! observation because those paths must agree on cell size. The displacement helper uses
//! physical coordinates and returns a vector oriented from the first point to the second.
//!
//! Sampling takes the caller's RNG so the scheduler controls when draws become committed.
//! The ordered cube proposals and rejection criteria are part of seeded replay. Keep model-
//! specific laws with their mechanisms and put common numerical operations here when they
//! share the same semantics.

// Use the same vector operations and constants across mechanisms.
use nalgebra::Vector3;
// Let the caller control which draws become part of the run state.
use rand::{RngExt, rngs::SmallRng};
// Keep the same sphere conversion factor in both directions.
use std::f64::consts::PI;

/// Convert a diameter in micrometers into cubic micrometers. Share this formula between
/// initialization and threshold resolution so growth and division compare the same quantity.
///
/// # Parameters
/// - `diameter`: Nonnegative spherical diameter in µm.
///
/// # Returns
/// The corresponding volume in µm³.
pub(crate) fn sphere_volume(diameter: f64) -> f64 {
    // Use diameter directly so thresholds and founder sizes take the same conversion path.
    (PI / 6.0) * diameter.powi(3)
}

/// Recover the equivalent spherical diameter from volume.
///
/// # Parameters
/// - `volume`: Spherical volume in µm³.
///
/// # Returns
/// Diameter in µm.
pub(crate) fn sphere_diameter(volume: f64) -> f64 {
    // Invert the same formula used during seeding and threshold resolution.
    (volume / (PI / 6.0)).cbrt()
}

/// Return the vector from the first center to the second in micrometers. Contact uses this
/// orientation to move the pair in opposite directions, and interactions use its length to
/// check range.
///
/// # Parameters
/// - `from`: Origin in µm.
/// - `to`: Endpoint in µm.
///
/// # Returns
/// The vector from the first center to the second in µm.
pub(crate) fn displacement(from: [f64; 3], to: [f64; 3]) -> Vector3<f64> {
    // Subtract in target-minus-source order so a positive correction points toward the target.
    Vector3::from(to) - Vector3::from(from)
}

/// Draw a uniform point from the unit ball by rejecting cube samples outside it. Preserve x,
/// y, z draw order so seeding and movement reproduce the same samples for the same random
/// state.
///
/// # Parameters
/// - `rng`: Mutable run stream consumed in x, y, z order for each proposal.
///
/// # Returns
/// A dimensionless vector distributed uniformly in the unit ball.
pub(crate) fn sample_ball(rng: &mut SmallRng) -> Vector3<f64> {
    // Repeat until a sample belongs to the unit ball.
    loop {
        // Use a cube as the proposal distribution before rejecting its corners.
        let vector = Vector3::new(
            // Draw x first to keep the seeded stream reproducible.
            rng.random_range(-1.0..1.0),
            // Draw y independently so the proposal is uniform across the cube.
            rng.random_range(-1.0..1.0),
            // Draw z last before testing the whole point.
            rng.random_range(-1.0..1.0),
        );
        // Accept the entire ball, including its surface.
        if vector.norm() <= 1.0 {
            // Keep the sampled radius because movement magnitude varies as well as direction.
            return vector;
        }
    }
}

/// Return a unit direction for division or a degenerate contact. Reject near-zero samples
/// before normalization so a coincident pair still gets a valid direction.
///
/// # Parameters
/// - `rng`: Mutable run stream used to sample a nondegenerate vector.
///
/// # Returns
/// A dimensionless unit vector with no preferred orientation.
pub(crate) fn sample_direction(rng: &mut SmallRng) -> Vector3<f64> {
    // Retry when the sampled vector is too small to normalize.
    loop {
        // Start from an isotropic distribution so the axis has no preferred direction.
        let vector = sample_ball(rng);
        // Use the same Euclidean length as the contact solver.
        let length = vector.norm();
        // Keep the divisor safely above zero.
        if length > 1e-12 {
            // Remove magnitude so the caller controls the physical displacement.
            return vector / length;
        }
    }
}
