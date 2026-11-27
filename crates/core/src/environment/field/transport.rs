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
//! order used by cells. A bounded worker pool can dispatch independent destination
//! z slabs after source addition. The current grid stays immutable until all slabs join.

// Advance the grid buffers in place after exchange.
use super::ScalarField;
// Pair each source increment with the concentration at the same index.
use ndarray::Zip;
// Partition the contiguous destination without sharing any mutable row between workers.
use rayon::prelude::*;

/// Below this resolution, a full grid is usually cheaper than dispatching slab work.
const PARALLEL_MIN_RESOLUTION: usize = 17;

// Keep numerical transport beside the grid and its boundary policy.
impl ScalarField {
    /// Advance the post-exchange grid after cell actions. Apply regional sources before the
    /// explicit diffusion and decay update, reading one buffer and writing the other so
    /// traversal order cannot change the stencil inputs.
    ///
    /// # Parameters
    /// - `self`: Mutable grid after all cell exchanges for the step.
    /// - `pool`: Optional bounded worker pool for the destination slabs.
    ///
    /// # Returns
    /// Commits regional sources and transport to the field in place.
    pub(crate) fn advance(&mut self, pool: Option<&rayon::ThreadPool>) {
        // Supply enters before diffusion so it can spread during this step.
        self.add_sources();
        // Source addition already completes the field step when both transport terms are disabled.
        if self.diffusion_step == 0.0 && self.decay_step == 0.0 {
            // Retain the current buffer without sweeping or swapping it.
            return;
        }
        // Evaluate every mutable node from the same source-updated grid.
        self.transport(pool);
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
    /// - `pool`: Optional worker pool confined to this stencil pass.
    ///
    /// # Returns
    /// Fills mutable scratch nodes for publication by the caller.
    fn transport(&mut self, pool: Option<&rayon::ThreadPool>) {
        // The boundary policy supplies one reusable interval for all three axes.
        let start = self.first_mutable;
        // Fixed-face grids skip one node on either end of each axis.
        let end = self.resolution - start;
        // Read the source's contiguous layout while borrowing the scratch buffer separately.
        let source = self
            .values
            .as_slice()
            .expect("contiguous current field buffer");
        // Each worker borrows a different contiguous destination plane.
        let destination = self
            .next
            .as_slice_mut()
            .expect("contiguous scratch field buffer");
        // Use the declared resolution for both strides and the face policy.
        let side = self.resolution;
        // Contiguous (z, y, x) layout puts exactly this many x/y nodes in a plane.
        let plane_size = side * side;
        // Capture coefficients by value so neither kernel borrows mutable field settings.
        let diffusion = self.diffusion_step;
        let decay = self.decay_step;
        // Both paths use the same update and leave the fixed z planes out entirely.
        let update = |(offset, target): (usize, &mut [f64])| {
            // The sub-slice starts at the first mutable plane, not necessarily z = 0.
            transport_plane(
                source,
                target,
                [side, start, end],
                offset + start,
                diffusion,
                decay,
            );
        };
        // Slice only the destination planes that contain mutable nodes.
        let planes = &mut destination[start * plane_size..end * plane_size];
        // Use the private run pool only when a stencil is large enough to amortize dispatch.
        if let Some(pool) = pool.filter(|_| side >= PARALLEL_MIN_RESOLUTION) {
            // Join all disjoint writes before the caller swaps buffers.
            pool.install(|| {
                planes
                    .par_chunks_exact_mut(plane_size)
                    .enumerate()
                    .for_each(update)
            });
        } else {
            // The inline path reads the same source rows and uses the same arithmetic.
            planes
                .chunks_exact_mut(plane_size)
                .enumerate()
                .for_each(update);
        }
    }
}

/// Apply one z plane by borrowing its contiguous source rows. Clamp a neighbor
/// row to the center at a sealed face. The caller excludes fixed faces.
///
/// # Parameters
/// - `source`: Old concentrations in contiguous z, y, x order, in µM.
/// - `target`: Scratch plane in y, x order with fixed-face values already initialized.
/// - `[side, start, end]`: Side length and half-open interval of mutable nodes.
/// - `z`: Current destination plane index.
/// - `diffusion`: Dimensionless diffusion coefficient for one explicit update.
/// - `decay`: Dimensionless decay coefficient for one explicit update.
///
/// # Returns
/// Replaces the mutable scratch nodes of the supplied plane.
///
/// # Panics
/// Panics if the buffer geometry does not match the declared side or plane index.
fn transport_plane(
    source: &[f64],
    target: &mut [f64],
    [side, start, end]: [usize; 3],
    z: usize,
    diffusion: f64,
    decay: f64,
) {
    // No index can exceed the highest node on its axis.
    let last = side - 1;
    // Borrow whole rows once per destination row to keep the x loop contiguous.
    let row = |plane, y| {
        // Convert (z, y) to the first x node of its contiguous row.
        let index = (plane * side + y) * side;
        // Each stored row has exactly one side's worth of concentrations.
        &source[index..index + side]
    };
    // Preserve fixed y rows by iterating the shared mutable interval only.
    for (y, output) in target
        // Split the plane along the contiguous x axis.
        .chunks_exact_mut(side)
        // Keep the physical y coordinate when the lower face is skipped.
        .enumerate()
        .take(end)
        .skip(start)
    {
        // Fetch the complete center row so the x neighbors share a single slice.
        let center = row(z, y);
        // Missing y- and z-neighbors are replaced by the center row at sealed faces.
        let y_minus = row(z, y.saturating_sub(1));
        let y_plus = row(z, (y + 1).min(last));
        let z_minus = row(z.saturating_sub(1), y);
        let z_plus = row((z + 1).min(last), y);

        // Interior x nodes need no per-node boundary checks. Borrow all seven slices
        // at the same length so their offsets represent the same mutable x interval.
        let interior = 1..last;
        // x shifts take the immediately preceding and following old nodes.
        let rows = [
            // Center and x neighbors in order, followed by the two y and two z neighbors.
            &center[interior.clone()],
            &center[..last - 1],
            &center[2..],
            &y_minus[interior.clone()],
            &y_plus[interior.clone()],
            &z_minus[interior.clone()],
            &z_plus[interior.clone()],
        ];
        // Dispatch interior math using aligned row slices to preserve x-fastest writes.
        update_interior(&mut output[interior], rows, diffusion, decay);

        // Only zero-flux fields evolve the two x faces.
        if start == 0 {
            // Missing negative x samples the left face itself.
            output[0] = stencil(
                center[0],
                [
                    center[0], center[1], y_minus[0], y_plus[0], z_minus[0], z_plus[0],
                ],
                diffusion,
                decay,
            );
            // Missing positive x samples the right face itself.
            output[last] = stencil(
                center[last],
                [
                    center[last - 1],
                    center[last],
                    y_minus[last],
                    y_plus[last],
                    z_minus[last],
                    z_plus[last],
                ],
                diffusion,
                decay,
            );
        }
    }
}

/// Update interior x nodes from aligned slices, with no per-node boundary selection.
///
/// # Parameters
/// - `output`: Mutable interior row in x order.
/// - `[center, x_minus, x_plus, y_minus, y_plus, z_minus, z_plus]`: Aligned old rows.
/// - `diffusion`: Dimensionless diffusion coefficient.
/// - `decay`: Dimensionless decay coefficient.
///
/// # Returns
/// Writes the explicit update for each node in the interior row.
fn update_interior(
    output: &mut [f64],
    [center, x_minus, x_plus, y_minus, y_plus, z_minus, z_plus]: [&[f64]; 7],
    diffusion: f64,
    decay: f64,
) {
    // Align the shifted x slices so the inner loop needs no indexed reads.
    let x = x_minus.iter().zip(x_plus);
    // Align the two adjacent y rows at each x position.
    let y = y_minus.iter().zip(y_plus);
    // Align the two adjacent z rows at each x position.
    let z = z_minus.iter().zip(z_plus);
    // The old center contributes to both the diffusion and decay terms.
    let nodes = output.iter_mut().zip(center).zip(x.zip(y).zip(z));
    for ((slot, &c), ((x, y), z)) in nodes {
        // Unpack each pair in the same negative-then-positive order as stencil.
        let (&xm, &xp) = x;
        let (&ym, &yp) = y;
        let (&zm, &zp) = z;
        // Do not reorder the additions. Their rounding is part of seeded replay.
        *slot = stencil(c, [xm, xp, ym, yp, zm, zp], diffusion, decay);
    }
}

/// Evaluate the six-neighbor diffusion numerator and decay from the old value.
///
/// # Parameters
/// - `center`: Old center concentration in µM.
/// - `[xm, xp, ym, yp, zm, zp]`: Axial neighbors, with missing neighbors clamped to center.
/// - `diffusion`: Dimensionless diffusion coefficient for one step.
/// - `decay`: Dimensionless decay coefficient for one step.
///
/// # Returns
/// Nonnegative updated concentration in µM with the existing sum and rounding order.
fn stencil(center: f64, [xm, xp, ym, yp, zm, zp]: [f64; 6], diffusion: f64, decay: f64) -> f64 {
    // Subtract the old center first so a uniform grid has an exact zero Laplacian.
    let laplacian = (xm - center)
        // Add the opposing x contribution before moving to y.
        + (xp - center)
        // Preserve the original negative then positive y order.
        + (ym - center)
        + (yp - center)
        // Finish the stencil with the two z contributions.
        + (zm - center)
        + (zp - center);
    // Apply explicit diffusion and decay from the same old concentration.
    (center + diffusion * laplacian - decay * center).max(0.0)
}
