//! Expose the contact solvers and their shared wall constraint.
//!
//! Mechanics runs after movement, growth, and division. The spherical force
//! solver accumulates on a fixed snapshot. Positional relaxation applies each
//! correction immediately, which lets subsequent pairs see the new centers.
//!
//! Each solver owns its traversal and displacement policy. Keeping the wall
//! rule in this module gives seeding and the solvers the same interpretation
//! of how a sphere fits inside the domain.

// Derive wall clearance from the current cell diameter.
use crate::Cell;

// Keep each solver's position visibility and draw order local to its own module.
mod forces;
mod relaxation;
mod snapshot;

/// Expose the spherical force parameters at the engine boundary.
pub use forces::SphericalMechanics;
/// Integrate spherical forces from a post-lifecycle snapshot.
pub(crate) use forces::integrate_forces;
/// Correct overlaps in stable traversal order.
pub(crate) use relaxation::relax_contacts;
/// Persist the selected snapshot relaxation algorithm for replay.
pub use snapshot::VERSION as SNAPSHOT_CONTACT_VERSION;
/// Evaluate each destination against the centers at the start of the sweep.
pub(crate) use snapshot::relax_snapshot;

/// Constrain one cell using its current radius and the cubic bounds. Call after seeding or
/// after growth and division because a center inside the cube can still have a sphere
/// extending through a wall.
///
/// # Parameters
/// - `cell`: Cell whose current radius determines wall clearance.
/// - `bounds`: Lower and upper coordinates of the cube, in µm.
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
/// - `position`: Mutable center in [x, y, z] order, in µm.
/// - `radius`: Nonnegative sphere radius in µm.
/// - `[min, max]`: Ordered lower and upper coordinates shared by all three axes, in µm.
///
/// # Returns
/// Clamps the center in place using the effective radius margin.
fn confine_center(position: &mut [f64; 3], radius: f64, [min, max]: [f64; 2]) {
    // Reserve room for the sphere. If it fills or exceeds the domain, center it.
    let radius = radius.min((max - min) / 2.0);
    // Apply the radius margin on both faces of every axis.
    *position = position.map(|coordinate| coordinate.clamp(min + radius, max - radius));
}
