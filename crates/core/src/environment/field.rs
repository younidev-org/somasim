//! Scalar concentration on a regular cubic grid, with positions in µm and concentrations in µM.
//!
//! Fixed faces represent exterior supply. Sealed faces evolve with zero normal flux.
//! Both policies use the same nearest-node lookup and explicit diffusion and decay update. The buffers use three-dimensional
//! ndarray indexing so each stencil offset identifies a physical axis.

// Reject invalid grid inputs before allocating buffers or stepping.
use anyhow::{Result, ensure};
// Use shaped buffers, aligned source iteration, and an interior view for fixed faces.
use ndarray::{Array3, Zip, s};

/// Select how all six faces of one field participate in transport.
#[derive(Clone, Copy)]
pub enum FieldBoundary {
    /// Hold face nodes at the supplied concentration in µM.
    FixedConcentration(f64),
    /// Update face nodes and omit diffusion links across the exterior.
    ZeroFlux,
}

/// A node-centered field with a boundary policy fixed at construction.
pub struct ScalarField {
    /// Physical coordinate of the first node on each axis, in µm.
    min_um: f64,
    /// Distance between adjacent nodes on any axis, in µm.
    spacing_um: f64,
    /// Node count per axis, including both face nodes.
    resolution: usize,
    /// Dimensionless diffusion coefficient DΔt/h² for this grid and step size.
    diffusion_step: f64,
    /// Dimensionless first-order decay coefficient λΔt for one step.
    decay_step: f64,
    /// First mutable node on each axis. Zero includes faces and one excludes them.
    first_mutable: usize,
    // Row-major (z, y, x) keeps x contiguous for the flat VTK export.
    /// Current concentrations in µM, indexed in z, y, x order.
    values: Array3<f64>,
    /// Transport output buffer. Under fixed concentration its faces match the current grid.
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
            (3..=256).contains(&resolution) && max > min && (max - min).is_finite(),
            // Keep geometry errors distinct from concentration or transport errors.
            "invalid field grid geometry"
        );
        // Check the starting concentrations before constructing the boundary.
        ensure!(
            // Validate both possible starting values.
            [initial, face_value]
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
    /// supply the same node.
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

    /// Return the common lower coordinate, spacing in micrometers, and node count per axis.
    /// Exporters can reconstruct physical positions from these values without copying the
    /// grid.
    ///
    /// # Parameters
    /// - `self`: Field whose cubic grid geometry is needed.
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
    /// - `self`: Field at the current completed grid state.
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
    /// - `self`: Field whose current concentrations are being summarized.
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
    /// - `self`: Grid that defines the origin, spacing, and resolution.
    /// - `position_um`: Physical query point in [x, y, z] order, in µm.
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
                // Keep out-of-domain samples on the closest face node.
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
    /// - `self`: Grid before exchanges for the current observation phase.
    /// - `position_um`: Cell center in [x, y, z] order, in µm.
    ///
    /// # Returns
    /// The nearest node’s concentration in µM, including the prescribed or evolving face value.
    pub(crate) fn sample(&self, position_um: [f64; 3]) -> f64 {
        // Read the same node that a later exchange at this center would address.
        self.values[self.node(position_um)]
    }

    /// Estimate a gradient at the nearest node using centered interior differences
    /// and one-sided differences at faces. Read this before any exchange.
    ///
    /// # Parameters
    /// - `self`: Grid at the desired observation boundary.
    /// - `position_um`: Sample position in physical x, y, z order, in µm.
    ///
    /// # Returns
    /// Concentration derivatives in x, y, z order, in µM/µm.
    pub fn gradient(&self, position_um: [f64; 3]) -> [f64; 3] {
        // Use the same nearest-node mapping as sensing and exchange.
        let node = self.node(position_um);
        // Return physical axis order even though the array stores z, y, x.
        std::array::from_fn(|axis| {
            // Map the derivative axis to the corresponding array axis.
            let axis = 2 - axis;
            // Keep both samples within the grid so faces use one-sided differences.
            let mut lo = node;
            let mut hi = node;
            // Saturate the lower index at the first node.
            lo[axis] = lo[axis].saturating_sub(1);
            // Clamp the upper index to the final node.
            hi[axis] = (hi[axis] + 1).min(self.resolution - 1);
            // Divide by h at a face and 2h in the interior.
            (self.values[hi] - self.values[lo]) / ((hi[axis] - lo[axis]) as f64 * self.spacing_um)
        })
    }

    /// Apply uptake and secretion to a sampled mutable node after observations finish. Uptake
    /// is limited by concentration left by earlier cells, and fixed faces retain the prescribed supply.
    ///
    /// # Parameters
    /// - `self`: Grid being mutated during exchange commit.
    /// - `position_um`: Starting cell center in [x, y, z] order, in µm.
    /// - `consume`: Requested uptake in µM per step, limited by available concentration.
    /// - `secrete`: Concentration increment in µM per step, applied after uptake.
    ///
    /// # Returns
    /// Updates the selected node in place unless it lies on a fixed face.
    pub(crate) fn exchange(&mut self, position_um: [f64; 3], consume: f64, secrete: f64) {
        // Use the observation mapping before checking the boundary policy.
        let index = self.node(position_um);
        // Reject exchange when any index lies on a fixed face.
        if index
            // Check all three array axes.
            .into_iter()
            // Allow exchange at sealed faces and protect fixed reservoirs.
            .all(|axis| (self.first_mutable..self.resolution - self.first_mutable).contains(&axis))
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
    /// - `self`: Mutable grid after all cell exchanges for the step.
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
