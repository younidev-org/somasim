//! Numerical operations on the space shared by cells and fields.
//!
//! Geometry queries are separate from contact and transport so a solver can
//! change without changing the scheduler or how model regions are authored.

// Keep the grid implementation private and export its public field type below.
mod field;
/// Make contact and wall constraints available to seeding and the scheduler.
pub(crate) mod mechanics;
/// Share candidate lookup between contact mechanics and biological interactions.
pub(crate) mod spatial;

/// Expose field construction and observation while keeping stencil details local.
pub use field::{FieldBoundary, ScalarField};
/// Expose the resolved parameters for the selectable force solver.
pub use mechanics::SphericalMechanics;
