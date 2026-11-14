//! Construct scalar grids and resolve regional supply into grid buffers.
//!
//! Validate geometry and explicit transport coefficients before allocating the
//! concentration and scratch grids. Initialize both buffers with the selected
//! boundary policy so a later transport swap preserves prescribed faces.
//!
//! Regional setup records initial values and accumulated source increments on
//! the mutable nodes. Resolving those regions here lets transport step through
//! numerical arrays without any region membership queries.

// Initialize the same buffers and policy used by observations and transport.
use super::{FieldBoundary, ScalarField};
// Share input limits and error codes with external validation.
use crate::{
    diagnostic::DiagnosticCode,
    limits::{
        MAX_GRID_RESOLUTION, MAX_INPUT_CONCENTRATION_UM, MIN_GRID_RESOLUTION, stable_transport,
    },
};
// Reject invalid grid inputs before allocation.
use anyhow::{Result, ensure};
// Fill the mutable subcube without replacing its prescribed faces.
use ndarray::{Array3, s};

// Let setup initialize the same grid storage used for observations and transport.
impl ScalarField {
    /// Initialize a cubic grid with interior and fixed face concentrations in micromolar.
    /// Supply dimensionless diffusion and decay coefficients for the chosen time step, since
    /// the constructor rejects values that violate the explicit update’s stability bound.
    ///
    /// # Parameters
    /// - `[min, max]`: Lower and upper node coordinates on all three axes, in µm.
    /// - `resolution`: Number of nodes per axis, including both boundary nodes.
    /// - `[initial, boundary]`: Interior and fixed face concentrations, respectively, in µM.
    /// - `diffusion_step`: Dimensionless diffusion coefficient DΔt/h², with h the node
    ///   spacing.
    /// - `decay_step`: Dimensionless decay coefficient λΔt.
    ///
    /// # Returns
    /// An initialized grid with matching fixed faces in both time buffers.
    ///
    /// # Errors
    /// Returns an error for invalid grid dimensions, invalid initial or boundary
    /// concentrations, or unstable transport coefficients.
    pub fn new(
        [min, max]: [f64; 2],
        resolution: usize,
        [initial, boundary]: [f64; 2],
        diffusion_step: f64,
        decay_step: f64,
    ) -> Result<Self> {
        // Preserve fixed faces for callers using the original constructor.
        Self::with_boundary(
            // Keep the same physical grid geometry.
            [min, max],
            // Retain the requested node count.
            resolution,
            // Seed the mutable interior with its own initial concentration.
            initial,
            // Treat the supplied boundary value as a fixed exterior reservoir.
            FieldBoundary::FixedConcentration(boundary),
            // Use the same dimensionless coefficients for the stencil.
            diffusion_step,
            // Use the same decay coefficient as for a sealed grid.
            decay_step,
        )
    }

    /// Initialize the grid with its chosen face policy. A sealed grid starts at
    /// the initial concentration everywhere because it has no exterior reservoir.
    ///
    /// # Parameters
    /// - `[min, max]`: Lower and upper node coordinates on all three axes, in µm.
    /// - `resolution`: Node count per axis, including both faces.
    /// - `initial`: Initial concentration of mutable nodes, in µM.
    /// - `boundary`: Fixed face concentration or zero normal flux.
    /// - `diffusion_step`: Dimensionless diffusion coefficient DΔt/h².
    /// - `decay_step`: Dimensionless first-order decay coefficient λΔt.
    ///
    /// # Returns
    /// Initialized concentration and scratch buffers for the selected policy.
    ///
    /// # Errors
    /// Rejects invalid grid geometry, concentrations, or unstable transport.
    pub fn with_boundary(
        [min, max]: [f64; 2],
        resolution: usize,
        initial: f64,
        boundary: FieldBoundary,
        diffusion_step: f64,
        decay_step: f64,
    ) -> Result<Self> {
        // Use one mutable range for initialization, exchange, sources, and transport.
        let (first_mutable, face_value) = match boundary {
            // A fixed face acts as a prescribed reservoir.
            FieldBoundary::FixedConcentration(value) => (1, value),
            // A sealed face is part of the evolving grid.
            FieldBoundary::ZeroFlux => (0, initial),
        };
        // Check geometry before allocating either cubic buffer.
        ensure!(
            // Require an interior node, bound memory use, and require positive finite spacing.
            (MIN_GRID_RESOLUTION as usize..=MAX_GRID_RESOLUTION as usize).contains(&resolution)
                && max > min
                && (max - min).is_finite(),
            // Keep geometry errors distinct from concentration or transport errors.
            DiagnosticCode::InvalidGridGeometry.error(format_args!(
                "invalid field grid geometry for bounds [{min}, {max}] and resolution {resolution}"
            ))
        );
        // Diagnose the initial value separately from the fixed face reservoir.
        ensure!(
            (0.0..=MAX_INPUT_CONCENTRATION_UM).contains(&initial),
            DiagnosticCode::InvalidInitialConcentration.error(format_args!(
                "initial concentration {initial} µM is outside 0..={MAX_INPUT_CONCENTRATION_UM}"
            ))
        );
        // Only a fixed boundary contributes an independent concentration input.
        ensure!(
            (0.0..=MAX_INPUT_CONCENTRATION_UM).contains(&face_value),
            DiagnosticCode::InvalidBoundaryConcentration.error(format_args!(
                "boundary concentration {face_value} µM is outside 0..={MAX_INPUT_CONCENTRATION_UM}"
            ))
        );
        // Reject unstable coefficients rather than relying on output clamping.
        ensure!(
            // Keep the center weight nonnegative and enforce the strict diffusion limit.
            stable_transport(diffusion_step, decay_step),
            // Report the coupled update failure so callers can adjust the time step.
            DiagnosticCode::UnstableTransport.error(format_args!(
                "unstable explicit field diffusion/decay with diffusion_step {diffusion_step} and decay_step {decay_step}"
            ))
        );
        // Fill all faces initially, then overwrite only interior nodes.
        let mut values = Array3::from_elem((resolution, resolution, resolution), face_value);
        // The upper endpoint mirrors the lower margin on every axis.
        let last = resolution - first_mutable;
        // Initialize all mutable nodes together before regional overrides.
        values
            // Exclude face reservoirs only for fixed concentration.
            .slice_mut(s![
                first_mutable..last,
                first_mutable..last,
                first_mutable..last
            ])
            // Keep faces and interior uniform when the grid is sealed.
            .fill(initial);
        // Return a grid ready to configure or advance.
        Ok(Self {
            // Store the common physical origin of all three axes.
            min_um: min,
            // Divide by intervals because nodes include both faces.
            spacing_um: (max - min) / (resolution - 1) as f64,
            // Retain the node count for indexing and export.
            resolution,
            // Keep the dimensionless coefficient for this run’s fixed time step.
            diffusion_step,
            // Keep the per-step decay coefficient alongside diffusion.
            decay_step,
            // Share the update range with all later writes.
            first_mutable,
            // Initialize fixed faces in the second buffer so swapping preserves them.
            next: values.clone(),
            // Allocate a source grid only if a region supplies concentration.
            sources: None,
            // Publish the initialized concentrations as step zero.
            values,
        })
    }

    /// Apply a point-membership predicate to mutable nodes before stepping. The last supplied
    /// initial value wins at overlaps, while source rates add because several regions may
    /// supply the same node. Callers must validate that concentrations and source
    /// increments are finite and nonnegative, and that summed sources remain finite.
    /// External model loaders perform these checks before configuring the grid.
    ///
    /// # Parameters
    /// - `self`: Grid whose interior initialization and sources are being configured.
    /// - `contains`: Membership predicate called with physical [x, y, z] coordinates in µm.
    /// - `initial_um`: Optional initial concentration override in µM.
    /// - `source_um_per_step`: Positive concentration increment in µM per step for each
    ///   matching mutable node. Zero leaves source values alone.
    ///
    /// # Returns
    /// Updates the initial concentration and source buffers in place.
    pub fn configure_region(
        &mut self,
        contains: impl Fn([f64; 3]) -> bool,
        initial_um: Option<f64>,
        source_um_per_step: f64,
    ) {
        // Use the same mutable bounds in all three directions.
        let start = self.first_mutable;
        // Leave fixed faces outside regional sources.
        let end = self.resolution - start;
        // Only a positive supply requires a writable source buffer for this region.
        let mut sources = (source_um_per_step > 0.0).then(|| {
            // Reuse contributions from previous regions when present.
            self.sources
                // Start an empty source grid with matching node coordinates.
                .get_or_insert_with(|| Array3::zeros(self.values.raw_dim()))
        });
        // Include outer planes only for sealed fields.
        for z in start..end {
            // Apply the same policy along y.
            for y in start..end {
                // Keep x contiguous for each regional write pass.
                for x in start..end {
                    // Pass the region predicate physical coordinates in x, y, z order.
                    let position = [x, y, z].map(|i| self.min_um + i as f64 * self.spacing_um);
                    // Apply this region only to nodes it contains.
                    if contains(position) {
                        // Translate physical coordinate order to ndarray storage order.
                        let index = [z, y, x];
                        // A source-only declaration leaves existing initial values intact.
                        if let Some(value) = initial_um {
                            // Allow later declarations to override this node’s initial value.
                            self.values[index] = value;
                        }
                        // Skip source writes when this region supplies nothing.
                        if let Some(sources) = &mut sources {
                            // Add overlapping supplies in declaration order.
                            sources[index] += source_um_per_step;
                        }
                    }
                }
            }
        }
    }
}
