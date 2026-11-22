//! Own scalar concentration and boundary policy on a regular cubic grid.
//!
//! This module maps physical positions to nodes and owns concentration sampling, gradients,
//! and exchange. The setup module initializes the buffers and regional supply. Concentrations are
//! measured in µM and positions in µm. The array uses z, y, x indexing with x contiguous so
//! the stencil offsets and exported node order agree.
//!
//! Sensing and exchange share nearest-node mapping to address the same location. Fixed faces
//! supply prescribed concentrations, while sealed faces evolve with zero normal flux. The
//! transport submodule advances this same grid after cellular exchange, leaving the public
//! grid API responsible for geometry and observation.

// Preserve the shaped buffers shared by setup, observation, and transport.
use ndarray::Array3;

// Separate construction and numerical stepping from the shared grid queries.
mod setup;
mod transport;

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

// Share the node lookup across sampling, gradient estimation, and exchange.
impl ScalarField {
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
        let resolution = self.resolution;
        // Apply identical nearest-node rules on each physical axis.
        let axes = position_um.map(|position| {
            // Convert micrometers to a fractional index relative to the grid origin.
            ((position - self.min_um) / self.spacing_um)
                // Select the nearest node, with positive midpoint ties going to the larger index.
                .round()
                // Keep out-of-domain samples on the closest face node.
                .clamp(0.0, (resolution - 1) as f64) as usize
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
            // Start the forward sample at the same observation node.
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
        // Fixed and authored exchanges use the same writable-node policy.
        if let Some(index) = self.exchange_node(position_um) {
            // Limit uptake to available concentration, then deposit secretion.
            self.values[index] = (self.values[index] - consume).max(0.0) + secrete;
        }
    }

    /// Resolve a writable exchange node in array order, using the sensing lookup.
    ///
    /// # Parameters
    /// - `self`: Field whose boundary policy controls writes.
    /// - `position_um`: Starting position in physical x, y, z order.
    ///
    /// # Returns
    /// The node address, or `None` at a prescribed face.
    pub(crate) fn exchange_node(&self, position_um: [f64; 3]) -> Option<[usize; 3]> {
        // Compute the same node used for concentration observations.
        let index = self.node(position_um);
        index
            // Check all three array axes.
            .into_iter()
            // Allow exchange at sealed faces and protect fixed reservoirs.
            .all(|axis| (self.first_mutable..self.resolution - self.first_mutable).contains(&axis))
            .then_some(index)
    }

    /// Read the committed concentration as the starting value of an exchange
    /// overlay. Later writes at the same node use the staged concentration.
    ///
    /// # Parameters
    /// - `self`: Field at the starting observation boundary.
    /// - `node`: Lattice index in z, y, x order returned by `exchange_node`.
    ///
    /// # Returns
    /// Starting node concentration in µM.
    pub(crate) fn exchange_value(&self, node: [usize; 3]) -> f64 {
        // Keep internal indexing out of the scheduler's exchange overlay.
        self.values[node]
    }

    /// Publish an accepted exchange only after planning succeeds. Transport
    /// uses the resulting concentration when advancing the field.
    ///
    /// # Parameters
    /// - `self`: Field being advanced at the current world boundary.
    /// - `node`: Writable lattice index in z, y, x order.
    /// - `concentration`: Finite, nonnegative concentration in µM after exchange.
    ///
    /// # Returns
    /// Replaces the node concentration in place.
    pub(crate) fn commit_exchange(&mut self, node: [usize; 3], concentration: f64) {
        // The scheduler validates bounds and finiteness before reaching commit.
        self.values[node] = concentration;
    }
}

// Compile isolated field checks only in test builds.
#[cfg(test)]
// Keep the test body outside the production source tree.
#[path = "../../tests/unit/field.rs"]
// Load the tests as a child module so they can inspect private grid state.
mod tests;
