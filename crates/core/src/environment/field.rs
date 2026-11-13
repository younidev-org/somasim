//! Scalar concentration on a regular cubic grid, with positions in µm and concentrations in µM.
//!
//! Fixed face nodes represent the exterior supply. Interior nodes accept
//! cell exchanges and regional sources, then advance together with an
//! explicit diffusion and decay update. The buffers use three-dimensional
//! ndarray indexing so each stencil offset identifies a physical axis.

// Reject invalid grid inputs before allocating buffers or stepping.
use anyhow::{Result, ensure};
// Use shaped buffers, aligned source iteration, and an interior view for fixed faces.
use ndarray::{Array3, Zip, s};

/// A node-centered field with fixed concentrations on all six faces.
pub struct ScalarField {
    /// Physical coordinate of the first node on each axis, in µm.
    min_um: f64,
    /// Distance between adjacent nodes on any axis, in µm.
    spacing_um: f64,
    /// Node count per axis, including the two fixed boundary nodes.
    resolution: usize,
    /// Dimensionless diffusion coefficient DΔt/h² for this grid and step size.
    diffusion_step: f64,
    /// Dimensionless first-order decay coefficient λΔt for one step.
    decay_step: f64,
    // Row-major (z, y, x) keeps x contiguous for the flat VTK export.
    /// Current concentrations in µM, indexed in z, y, x order.
    values: Array3<f64>,
    /// Transport output buffer with fixed faces matching the current grid.
    next: Array3<f64>,
    // Allocate another cubic buffer only for fields with a regional source.
    /// Summed regional supply in µM per step at each node, when configured.
    sources: Option<Array3<f64>>,
}

// Keep initialization, observation, and transport behind the grid layout contract.
impl ScalarField {
    /// Initialize a cubic grid with interior and fixed face concentrations in micromolar.
    /// Supply dimensionless diffusion and decay coefficients for the chosen time step, since
    /// the constructor rejects values that violate the explicit update’s stability bound.
    ///
    /// # Parameters
    /// - `[min, max]` — Lower and upper node coordinates on all three axes, in µm.
    /// - `resolution` — Number of nodes per axis, including both boundary nodes.
    /// - `[initial, boundary]` — Interior and fixed face concentrations, respectively, in µM.
    /// - `diffusion_step` — Dimensionless diffusion coefficient DΔt/h², with h the node
    ///   spacing.
    /// - `decay_step` — Dimensionless decay coefficient λΔt.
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
        // Check geometry before allocating either cubic buffer.
        ensure!(
            // Require an interior node, bound memory use, and require positive finite spacing.
            (3..=256).contains(&resolution) && max > min && (max - min).is_finite(),
            // Keep geometry errors distinct from concentration or transport errors.
            "invalid field grid geometry"
        );
        // Check the starting concentrations before constructing the boundary.
        ensure!(
            // Validate both possible starting values.
            [initial, boundary]
                // Check each value independently.
                .into_iter()
                // Reject negative, non-finite, or excessive concentrations.
                .all(|value| (0.0..=1e15).contains(&value)),
            // Identify the inputs to correct before configuring regions.
            "invalid initial or boundary field concentration"
        );
        // Combine the losses from six neighbors and first-order decay.
        let loss = 6.0 * diffusion_step + decay_step;
        // Reject unstable coefficients rather than relying on output clamping.
        ensure!(
            // Keep the center weight nonnegative and enforce the strict diffusion limit.
            (0.0..1.0 / 6.0).contains(&diffusion_step) && decay_step >= 0.0 && loss <= 1.0,
            // Report the coupled update failure so callers can adjust the time step.
            "unstable explicit field diffusion/decay"
        );
        // Fill all faces initially, then overwrite only interior nodes.
        let mut values = Array3::from_elem((resolution, resolution, resolution), boundary);
        // Use the last node as the exclusive interior endpoint on each axis.
        let last = resolution - 1;
        // Apply the interior value through a view of the allocated grid.
        values
            // Exclude both fixed faces along each axis.
            .slice_mut(s![1..last, 1..last, 1..last])
            // Give every interior node the same starting concentration before regional overrides.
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
            // Initialize fixed faces in the second buffer so swapping preserves them.
            next: values.clone(),
            // Allocate a source grid only if a region supplies concentration.
            sources: None,
            // Publish the initialized concentrations as step zero.
            values,
        })
    }

    /// Apply a point-membership predicate to interior nodes before stepping. The last supplied
    /// initial value wins at overlaps, while source rates add because several regions may
    /// supply the same node.
    ///
    /// # Parameters
    /// - `self` — Grid whose interior initialization and sources are being configured.
    /// - `contains` — Membership predicate called with physical [x, y, z] coordinates in µm.
    /// - `initial_um` — Optional initial concentration override in µM.
    /// - `source_um_per_step` — Positive concentration increment in µM per step for each
    ///   matching interior node. Zero leaves source values alone.
    ///
    /// # Returns
    /// Updates the initial concentration and source buffers in place.
    pub fn configure_region(
        &mut self,
        contains: impl Fn([f64; 3]) -> bool,
        initial_um: Option<f64>,
        source_um_per_step: f64,
    ) {
        // Use the same interior bounds in all three directions.
        let n = self.resolution;
        // Only a positive supply requires a writable source buffer for this region.
        let mut sources = (source_um_per_step > 0.0).then(|| {
            // Reuse contributions from previous regions when present.
            self.sources
                // Start an empty source grid with matching node coordinates.
                .get_or_insert_with(|| Array3::zeros(self.values.raw_dim()))
        });
        // Visit interior planes and leave the outer z faces fixed.
        for z in 1..n - 1 {
            // Exclude the y faces from regional writes.
            for y in 1..n - 1 {
                // Visit contiguous interior nodes and leave the x faces fixed.
                for x in 1..n - 1 {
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

    /// Return the common lower coordinate, spacing in micrometers, and node count per axis.
    /// Exporters can reconstruct physical positions from these values without copying the
    /// grid.
    ///
    /// # Parameters
    /// - `self` — Field whose cubic grid geometry is needed.
    ///
    /// # Returns
    /// A tuple containing the common axis origin in µm, spacing in µm, and node count per
    /// axis.
    pub fn geometry(&self) -> (f64, f64, usize) {
        // Give exporters the three values needed to reconstruct the physical grid.
        (self.min_um, self.spacing_um, self.resolution)
    }

    /// Borrow contiguous concentrations with x varying fastest. Exporters can stream the slice
    /// in VTK node order without transposing the internally indexed z, y, x array.
    ///
    /// # Parameters
    /// - `self` — Field at the current completed grid state.
    ///
    /// # Returns
    /// A borrowed slice of concentrations in µM, with x varying fastest.
    pub fn values(&self) -> &[f64] {
        // Read the currently committed buffer.
        self.values
            // Borrow contiguous values in x-fastest order for VTK.
            .as_slice()
            // Rely on owned row-major buffers that are never transposed.
            .expect("field buffers use contiguous (z, y, x) layout")
    }

    /// Report the minimum and maximum concentration across the grid, including fixed faces.
    /// Use this for per-frame summaries so the displayed range matches the exported dataset.
    ///
    /// # Parameters
    /// - `self` — Field whose current concentrations are being summarized.
    ///
    /// # Returns
    /// The inclusive minimum and maximum in µM, including fixed face nodes.
    pub fn range_um(&self) -> [f64; 2] {
        // Include fixed faces in the summary because they are part of the exported dataset.
        self.values
            // Read each stored concentration without creating a copy.
            .iter()
            // Start from extrema sentinels so the first node sets both ends.
            .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], &value| {
                // Expand the reported range only when a node lies outside it.
                [lo.min(value), hi.max(value)]
            })
    }

    // Sensing and exchange share the lookup so a cell reads the node it can change.
    // Clamp at the faces to preserve the prescribed boundary value for edge samples.
    /// Map a physical center to the nearest node, clamping to the grid and resolving in-domain
    /// midpoint ties toward the higher index. Sensing and exchange share this mapping so they
    /// refer to the same node.
    ///
    /// # Parameters
    /// - `self` — Grid that defines the origin, spacing, and resolution.
    /// - `position_um` — Physical query point in [x, y, z] order, in µm.
    ///
    /// # Returns
    /// Nearest node index in array order [z, y, x], clamped to the grid.
    fn node(&self, position_um: [f64; 3]) -> [usize; 3] {
        // Use the stored node count to derive the last valid index.
        let n = self.resolution;
        // Apply identical nearest-node rules on each physical axis.
        let axes = position_um.map(|position| {
            // Convert micrometers to a fractional index relative to the grid origin.
            ((position - self.min_um) / self.spacing_um)
                // Select the nearest node, with positive midpoint ties going to the larger index.
                .round()
                // Keep out-of-domain samples on the closest fixed face.
                .clamp(0.0, (n - 1) as f64) as usize
        });
        // Name the physical axes before changing their order.
        let [x, y, z] = axes;
        // Return the array index with x as the contiguous axis.
        [z, y, x]
    }

    /// Read concentration in micromolar at a cell’s nearest node. Use during the observation
    /// phase, before any exchange, so cell decisions see the same starting concentrations.
    ///
    /// # Parameters
    /// - `self` — Grid before exchanges for the current observation phase.
    /// - `position_um` — Cell center in [x, y, z] order, in µm.
    ///
    /// # Returns
    /// The nearest node’s concentration in µM, including the fixed value if the sample lands
    /// on a face.
    pub(crate) fn sample(&self, position_um: [f64; 3]) -> f64 {
        // Read the same node that a later exchange at this center would address.
        self.values[self.node(position_um)]
    }

    /// Apply uptake and secretion to a sampled interior node after observations finish. Uptake
    /// is limited by concentration left by earlier cells, and face nodes retain the prescribed
    /// supply.
    ///
    /// # Parameters
    /// - `self` — Grid being mutated during exchange commit.
    /// - `position_um` — Starting cell center in [x, y, z] order, in µm.
    /// - `consume` — Requested uptake in µM per step, limited by available concentration.
    /// - `secrete` — Concentration increment in µM per step, applied after uptake.
    ///
    /// # Returns
    /// Updates the selected interior node in place. A face sample leaves the field unchanged.
    pub(crate) fn exchange(&mut self, position_um: [f64; 3], consume: f64, secrete: f64) {
        // Use the observation mapping before applying the interior-only constraint.
        let index = self.node(position_um);
        // Reject exchange when any index lies on a fixed face.
        if index
            // Check all three array axes.
            .into_iter()
            // Only interior nodes may gain or lose concentration through cells.
            .all(|axis| (1..self.resolution - 1).contains(&axis))
        {
            // Limit uptake to available concentration, then deposit secretion.
            self.values[index] = (self.values[index] - consume).max(0.0) + secrete;
        }
    }

    /// Advance the post-exchange grid after cell actions. Apply regional sources before the
    /// explicit diffusion and decay update, reading one buffer and writing the other so
    /// traversal order cannot change the stencil inputs.
    ///
    /// # Parameters
    /// - `self` — Mutable grid after all cell exchanges for the step.
    ///
    /// # Returns
    /// Commits regional sources and transport to the field in place.
    pub(crate) fn advance(&mut self) {
        // Supply enters before diffusion so it can spread during this step.
        if let Some(sources) = &self.sources {
            // Traverse the committed grid as the destination for source additions.
            Zip::from(&mut self.values)
                // Pair each concentration with its source at the same index.
                .and(sources)
                // Add the full per-step source before transport begins.
                .for_each(|value, source| *value += source);
        }
        // Source addition already completes the field step when both transport terms are disabled.
        if self.diffusion_step == 0.0 && self.decay_step == 0.0 {
            // Retain the current buffer without sweeping or swapping it.
            return;
        }
        // Use the common node count to define the stencil’s interior.
        let n = self.resolution;
        // Read one grid and write the other so every update sees the same concentrations.
        let c = &self.values;
        // Leave both z faces unchanged in the destination buffer.
        for z in 1..n - 1 {
            // Keep the fixed y faces out of the stencil update.
            for y in 1..n - 1 {
                // Visit contiguous interior nodes while preserving both x faces.
                for x in 1..n - 1 {
                    // Reuse the old center concentration in every directional difference.
                    let center = c[[z, y, x]];
                    // Keep the neighbor order for reproducible rounding. Subtracting the center
                    // first also makes a uniform grid's Laplacian exactly zero.
                    // Start with the negative x neighbor in the established sum order.
                    let laplacian = (c[[z, y, x - 1]] - center)
                        // Add the opposing x contribution.
                        + (c[[z, y, x + 1]] - center)
                        // Add the negative y contribution without mixing in updated nodes.
                        + (c[[z, y - 1, x]] - center)
                        // Complete the y contributions from the same input grid.
                        + (c[[z, y + 1, x]] - center)
                        // Add the adjacent lower z plane.
                        + (c[[z - 1, y, x]] - center)
                        // Complete the six-neighbor stencil with the upper z plane.
                        + (c[[z + 1, y, x]] - center);
                    // Apply the scaled diffusion increment to the starting center.
                    self.next[[z, y, x]] = (center + self.diffusion_step * laplacian
                        // Apply decay to the same starting value used by the explicit stencil.
                        - self.decay_step * center)
                        // Prevent a negative concentration from reaching cell observations.
                        .max(0.0);
                }
            }
        }
        // Publish the completed stencil update without copying the grid.
        std::mem::swap(&mut self.values, &mut self.next);
    }
}

// Compile isolated field checks only in test builds.
#[cfg(test)]
// Keep the test body outside the production source tree.
#[path = "../../tests/unit/field.rs"]
// Load the tests as a child module so they can inspect private grid state.
mod tests;
