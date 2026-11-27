//! Group the spatial and numerical operations that cells and fields share.
//!
//! The spatial index produces candidate neighborhoods. The caller supplies the geometric
//! cutoff and decides how to use those candidates. Mechanics updates cell centers, and
//! scalar fields own grid observation, exchange, and transport.
//!
//! These modules work with explicit inputs and keep the details of each numerical method
//! local. The scheduler can therefore decide which positions and concentrations a phase sees
//! without taking responsibility for bucket layout, contact forces, or stencil arithmetic.

// Keep the grid implementation private and export its public field type below.
mod field;
/// Make contact and wall constraints available to seeding and the scheduler.
pub(crate) mod mechanics;
/// Share candidate lookup between contact mechanics and biological interactions.
pub(crate) mod spatial;

/// Expose field construction and observation while keeping stencil details local.
pub use field::{FieldBoundary, ScalarField};
/// Expose the resolved parameters for the selectable force solver.
pub use mechanics::{SNAPSHOT_CONTACT_VERSION, SphericalMechanics};
