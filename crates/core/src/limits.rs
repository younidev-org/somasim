//! Numerical limits shared by source validation and checked engine construction.
//!
//! Source loaders use these values to report invalid inputs at their declaration
//! paths. The engine checks them again at its typed boundary so callers outside
//! the loader face the same constraints. Solver-specific policy stays beside the
//! corresponding solver, and experiments supply biological rates and coefficients.

/// Maximum absolute coordinate of a cubic world in µm.
pub const MAX_DOMAIN_COORDINATE_UM: i32 = 1_000_000;
/// Maximum extension of a sphere's interaction radius in µm.
pub const MAX_INTERACTION_MARGIN_UM: f64 = MAX_DOMAIN_COORDINATE_UM as f64;
/// Upper bound on repulsion and attraction coefficients in model force units per µm.
pub const MAX_FORCE_COEFFICIENT: f64 = 1e12;
/// Minimum initial cell diameter in µm.
pub const MIN_CELL_DIAMETER_UM: f64 = 0.01;
/// Minimum cutoff for local biological interactions in µm.
pub const MIN_INTERACTION_RADIUS_UM: f64 = 0.01;
/// Smallest accepted daughter-to-parent volume ratio.
pub const MIN_DIVISION_RATIO: f64 = 1e-6;
/// Largest accepted daughter-to-parent volume ratio.
pub const MAX_DIVISION_RATIO: f64 = 1e6;
/// Minimum field resolution per axis, including faces and at least one interior node.
pub const MIN_GRID_RESOLUTION: u32 = 3;
/// Maximum field resolution per axis, bounding each cubic buffer.
pub const MAX_GRID_RESOLUTION: u32 = 256;
/// Accepted maximum for authored starting concentrations and thresholds in µM.
pub const MAX_INPUT_CONCENTRATION_UM: f64 = 1e15;

/// Check the explicit six-neighbor diffusion and first-order decay stability
/// bounds. Both adapters and grid construction use this same predicate.
///
/// # Parameters
/// - `diffusion_step`: Dimensionless DΔt/h².
/// - `decay_step`: Dimensionless λΔt.
///
/// # Returns
/// True when the coefficients satisfy the strict diffusion bound and preserve
/// a nonnegative center weight.
pub fn stable_transport(diffusion_step: f64, decay_step: f64) -> bool {
    // Each of the six stencil neighbors contributes one diffusion weight.
    let loss = 6.0 * diffusion_step + decay_step;
    // Range and ordered comparisons reject nonfinite coefficients.
    (0.0..1.0 / 6.0).contains(&diffusion_step) && decay_step >= 0.0 && loss <= 1.0
}
