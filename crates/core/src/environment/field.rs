//! Scalar concentration on a regular cubic grid, with positions in µm and concentrations in µM.
//!
//! Fixed face nodes represent the exterior supply. Interior nodes accept
//! cell exchanges and regional sources, then advance together with an
//! explicit diffusion and decay update. The buffers use three-dimensional
//! ndarray indexing so each stencil offset identifies a physical axis.

use anyhow::{Result, ensure};
use ndarray::{Array3, Zip, s};

/// A node-centered field with fixed concentrations on all six faces.
pub struct ScalarField {
    min_um: f64,
    spacing_um: f64,
    resolution: usize,
    diffusion_step: f64,
    decay_step: f64,
    // Row-major (z, y, x) keeps x contiguous for the flat VTK export.
    values: Array3<f64>,
    next: Array3<f64>,
    // Allocate another cubic buffer only for fields with a regional source.
    sources: Option<Array3<f64>>,
}

impl ScalarField {
    /// Initialize a cubic grid with interior and fixed face concentrations in micromolar.
    /// Supply dimensionless diffusion and decay coefficients for the chosen time step, since
    /// the constructor rejects values that violate the explicit update’s stability bound.
    pub fn new(
        [min, max]: [f64; 2],
        resolution: usize,
        [initial, boundary]: [f64; 2],
        diffusion_step: f64,
        decay_step: f64,
    ) -> Result<Self> {
        ensure!(
            (3..=256).contains(&resolution) && max > min && (max - min).is_finite(),
            "invalid field grid geometry"
        );
        ensure!(
            [initial, boundary]
                .into_iter()
                .all(|value| (0.0..=1e15).contains(&value)),
            "invalid initial or boundary field concentration"
        );
        let loss = 6.0 * diffusion_step + decay_step;
        ensure!(
            (0.0..1.0 / 6.0).contains(&diffusion_step) && decay_step >= 0.0 && loss <= 1.0,
            "unstable explicit field diffusion/decay"
        );
        let mut values = Array3::from_elem((resolution, resolution, resolution), boundary);
        let last = resolution - 1;
        values
            .slice_mut(s![1..last, 1..last, 1..last])
            .fill(initial);
        Ok(Self {
            min_um: min,
            spacing_um: (max - min) / (resolution - 1) as f64,
            resolution,
            diffusion_step,
            decay_step,
            next: values.clone(),
            sources: None,
            values,
        })
    }

    /// Apply a point-membership predicate to interior nodes before stepping. The last supplied
    /// initial value wins at overlaps, while source rates add because several regions may
    /// supply the same node.
    pub fn configure_region(
        &mut self,
        contains: impl Fn([f64; 3]) -> bool,
        initial_um: Option<f64>,
        source_um_per_step: f64,
    ) {
        let n = self.resolution;
        let mut sources = (source_um_per_step > 0.0).then(|| {
            self.sources
                .get_or_insert_with(|| Array3::zeros(self.values.raw_dim()))
        });
        for z in 1..n - 1 {
            for y in 1..n - 1 {
                for x in 1..n - 1 {
                    let position = [x, y, z].map(|i| self.min_um + i as f64 * self.spacing_um);
                    if contains(position) {
                        let index = [z, y, x];
                        if let Some(value) = initial_um {
                            self.values[index] = value;
                        }
                        if let Some(sources) = &mut sources {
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
    pub fn geometry(&self) -> (f64, f64, usize) {
        (self.min_um, self.spacing_um, self.resolution)
    }

    /// Borrow contiguous concentrations with x varying fastest. Exporters can stream the slice
    /// in VTK node order without transposing the internally indexed z, y, x array.
    pub fn values(&self) -> &[f64] {
        self.values
            .as_slice()
            .expect("field buffers use contiguous (z, y, x) layout")
    }

    /// Report the minimum and maximum concentration across the grid, including fixed faces.
    /// Use this for per-frame summaries so the displayed range matches the exported dataset.
    pub fn range_um(&self) -> [f64; 2] {
        self.values
            .iter()
            .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], &value| {
                [lo.min(value), hi.max(value)]
            })
    }

    // Sensing and exchange share the lookup so a cell reads the node it can change.
    // Clamp at the faces to preserve the prescribed boundary value for edge samples.
    /// Map a physical center to the nearest node, clamping to the grid and resolving in-domain
    /// midpoint ties toward the higher index. Sensing and exchange share this mapping so they
    /// refer to the same node.
    fn node(&self, position_um: [f64; 3]) -> [usize; 3] {
        let n = self.resolution;
        let axes = position_um.map(|position| {
            ((position - self.min_um) / self.spacing_um)
                .round()
                .clamp(0.0, (n - 1) as f64) as usize
        });
        let [x, y, z] = axes;
        [z, y, x]
    }

    /// Read concentration in micromolar at a cell’s nearest node. Use during the observation
    /// phase, before any exchange, so cell decisions see the same starting concentrations.
    pub(crate) fn sample(&self, position_um: [f64; 3]) -> f64 {
        self.values[self.node(position_um)]
    }

    /// Apply uptake and secretion to a sampled interior node after observations finish. Uptake
    /// is limited by concentration left by earlier cells, and face nodes retain the prescribed
    /// supply.
    pub(crate) fn exchange(&mut self, position_um: [f64; 3], consume: f64, secrete: f64) {
        let index = self.node(position_um);
        if index
            .into_iter()
            .all(|axis| (1..self.resolution - 1).contains(&axis))
        {
            self.values[index] = (self.values[index] - consume).max(0.0) + secrete;
        }
    }

    /// Advance the post-exchange grid after cell actions. Apply regional sources before the
    /// explicit diffusion and decay update, reading one buffer and writing the other so
    /// traversal order cannot change the stencil inputs.
    pub(crate) fn advance(&mut self) {
        // Supply enters before diffusion so it can spread during this step.
        if let Some(sources) = &self.sources {
            Zip::from(&mut self.values)
                .and(sources)
                .for_each(|value, source| *value += source);
        }
        if self.diffusion_step == 0.0 && self.decay_step == 0.0 {
            return;
        }
        let n = self.resolution;
        // Read one grid and write the other so every update sees the same concentrations.
        let c = &self.values;
        for z in 1..n - 1 {
            for y in 1..n - 1 {
                for x in 1..n - 1 {
                    let center = c[[z, y, x]];
                    // Keep the neighbor order for reproducible rounding. Subtracting the center
                    // first also makes a uniform grid's Laplacian exactly zero.
                    let laplacian = (c[[z, y, x - 1]] - center)
                        + (c[[z, y, x + 1]] - center)
                        + (c[[z, y - 1, x]] - center)
                        + (c[[z, y + 1, x]] - center)
                        + (c[[z - 1, y, x]] - center)
                        + (c[[z + 1, y, x]] - center);
                    self.next[[z, y, x]] = (center + self.diffusion_step * laplacian
                        - self.decay_step * center)
                        .max(0.0);
                }
            }
        }
        std::mem::swap(&mut self.values, &mut self.next);
    }
}

#[cfg(test)]
#[path = "../../tests/unit/field.rs"]
mod tests;
