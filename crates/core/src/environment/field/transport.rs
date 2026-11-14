//! Apply regional supply, diffusion, and decay after cell exchange.
//!
//! Add source increments before the stencil so they can diffuse during the current field
//! advance. The explicit update reads the source-adjusted grid and writes to a separate
//! buffer. Swapping after the complete sweep gives every node the same old-time input and
//! leaves the updated concentrations ready for the next cell observation.
//!
//! The mutable node range comes from the grid's boundary policy. Fixed faces retain their
//! values, and missing neighbors at sealed faces contribute zero flux. The ordered neighbor
//! sum preserves floating-point replay and keeps transport independent of the traversal
//! order used by cells.

// Advance the grid buffers in place after exchange.
use super::ScalarField;
// Pair each source increment with the concentration at the same index.
use ndarray::Zip;

// Keep numerical transport beside the grid and its boundary policy.
impl ScalarField {
    /// Advance the post-exchange grid after cell actions. Apply regional sources before the
    /// explicit diffusion and decay update, reading one buffer and writing the other so
    /// traversal order cannot change the stencil inputs.
    ///
    /// # Parameters
    /// - `self`: Mutable grid after all cell exchanges for the step.
    ///
    /// # Returns
    /// Commits regional sources and transport to the field in place.
    pub(crate) fn advance(&mut self) {
        // Supply enters before diffusion so it can spread during this step.
        self.add_sources();
        // Source addition already completes the field step when both transport terms are disabled.
        if self.diffusion_step == 0.0 && self.decay_step == 0.0 {
            // Retain the current buffer without sweeping or swapping it.
            return;
        }
        // Evaluate every mutable node from the same source-updated grid.
        self.transport();
        // Publish the completed stencil update without copying the grid.
        std::mem::swap(&mut self.values, &mut self.next);
    }
    /// Add resolved regional supply before the old grid is read by transport.
    ///
    /// # Parameters
    /// - `self`: Destination field after cellular exchange.
    ///
    /// # Returns
    /// Updates concentrations in place when sources exist.
    fn add_sources(&mut self) {
        // Supply enters before diffusion so it can spread during this step.
        if let Some(sources) = &self.sources {
            // Traverse the committed grid as the destination for source additions.
            Zip::from(&mut self.values)
                // Pair each concentration with its source at the same index.
                .and(sources)
                // Add the full per-step source before transport begins.
                .for_each(|value, source| *value += source);
        }
    }

    /// Evaluate the explicit stencil over mutable nodes into the scratch grid.
    ///
    /// # Parameters
    /// - `self`: Field with a stable current buffer and separate scratch buffer.
    ///
    /// # Returns
    /// Fills mutable scratch nodes for publication by the caller.
    fn transport(&mut self) {
        // Read the edge index for the clamped neighbor lookup.
        let last = self.resolution - 1;
        // Include face nodes only when they are part of the evolving field.
        let start = self.first_mutable;
        // Exclude the last plane on every axis for fixed concentration.
        let end = self.resolution - start;
        // Read one grid and write the other so every update sees the same concentrations.
        let c = &self.values;
        // Sweep only the nodes that the policy allows to evolve.
        for z in start..end {
            // Use the same mutable interval on every axis.
            for y in start..end {
                // Keep the innermost loop contiguous.
                for x in start..end {
                    // Evaluate the six neighbors in their established sum order.
                    let (center, laplacian) = laplacian(c, [z, y, x], last);
                    // Apply the scaled diffusion increment to the starting center.
                    self.next[[z, y, x]] = (center + self.diffusion_step * laplacian
                        // Apply decay to the same starting value used by the explicit stencil.
                        - self.decay_step * center)
                        // Prevent a negative concentration from reaching cell observations.
                        .max(0.0);
                }
            }
        }
    }
}

/// Read the center and its discrete six-neighbor Laplacian numerator.
/// Preserve addition order so threshold decisions replay the same way.
///
/// # Parameters
/// - `c`: Immutable concentration grid in z, y, x order.
/// - `[z, y, x]`: Grid indices in z, y, x order.
/// - `last`: Highest node index along each axis.
///
/// # Returns
/// Center concentration and sum of neighbor differences in µM.
fn laplacian(c: &ndarray::Array3<f64>, [z, y, x]: [usize; 3], last: usize) -> (f64, f64) {
    // Reuse the old center concentration in every directional difference.
    let center = c[[z, y, x]];
    // Keep the neighbor order for reproducible rounding. Subtracting the center
    // first also makes a uniform grid's Laplacian exactly zero.
    // Missing neighbors contribute zero by sampling the center itself.
    // Start with the negative x neighbor in the established sum order.
    let laplacian = (c[[z, y, x.saturating_sub(1)]] - center)
        // Add the opposing x contribution.
        + (c[[z, y, (x + 1).min(last)]] - center)
        // Add the negative y contribution without mixing in updated nodes.
        + (c[[z, y.saturating_sub(1), x]] - center)
        // Complete the y contributions from the same input grid.
        + (c[[z, (y + 1).min(last), x]] - center)
        // Add the adjacent lower z plane.
        + (c[[z.saturating_sub(1), y, x]] - center)
        // Complete the six-neighbor stencil with the upper z plane.
        + (c[[(z + 1).min(last), y, x]] - center);
    // Pass the unchanged center to the decay term.
    (center, laplacian)
}
