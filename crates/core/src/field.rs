//! Scalar concentration on a regular cubic grid, with positions in µm and concentrations in µM.
//!
//! Fixed face nodes represent the exterior supply. Interior nodes accept
//! cell exchanges and regional sources, then advance together with an
//! explicit diffusion and decay update.

use anyhow::{Result, ensure};

/// A node-centered field with fixed concentrations on all six faces.
pub struct ScalarField {
    min_um: f64,
    spacing_um: f64,
    resolution: usize,
    diffusion_step: f64,
    decay_step: f64,
    values: Vec<f64>,
    next: Vec<f64>,
    sources: Vec<f64>,
}

impl ScalarField {
    /// Supply `[interior, boundary]` concentrations, `D * dt / h²`, and `decay * dt`.
    ///
    /// The stability check keeps the center weight of the six-neighbor update nonnegative.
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
        let mut values = vec![boundary; resolution.pow(3)];
        for z in 1..resolution - 1 {
            for y in 1..resolution - 1 {
                let start = resolution * (y + resolution * z);
                values[start + 1..start + resolution - 1].fill(initial);
            }
        }
        Ok(Self {
            min_um: min,
            spacing_um: (max - min) / (resolution - 1) as f64,
            resolution,
            diffusion_step,
            decay_step,
            next: values.clone(),
            sources: Vec::new(),
            values,
        })
    }

    /// Apply a region to matching interior nodes, preserving the fixed exterior supply.
    ///
    /// Overlapping regions use the last supplied initial value and sum their source rates.
    pub fn configure_region(
        &mut self,
        contains: impl Fn([f64; 3]) -> bool,
        initial_um: Option<f64>,
        source_um_per_step: f64,
    ) {
        let n = self.resolution;
        if source_um_per_step > 0.0 && self.sources.is_empty() {
            self.sources.resize(self.values.len(), 0.0);
        }
        for z in 1..n - 1 {
            for y in 1..n - 1 {
                for x in 1..n - 1 {
                    let position = [x, y, z].map(|i| self.min_um + i as f64 * self.spacing_um);
                    if contains(position) {
                        let i = x + n * (y + n * z);
                        if let Some(value) = initial_um {
                            self.values[i] = value;
                        }
                        if source_um_per_step > 0.0 {
                            self.sources[i] += source_um_per_step;
                        }
                    }
                }
            }
        }
    }

    /// Return the common axis origin, node spacing, and node count per axis.
    pub fn geometry(&self) -> (f64, f64, usize) {
        (self.min_um, self.spacing_um, self.resolution)
    }

    /// Concentrations in x-fastest order, with index `x + n * (y + n * z)`.
    pub fn values(&self) -> &[f64] {
        &self.values
    }

    pub fn range_um(&self) -> [f64; 2] {
        self.values
            .iter()
            .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], &value| {
                [lo.min(value), hi.max(value)]
            })
    }

    // Sensing and exchange share the lookup so a cell reads the node it can change.
    fn node(&self, position_um: [f64; 3]) -> ([usize; 3], usize) {
        let n = self.resolution;
        let axes = position_um.map(|position| {
            ((position - self.min_um) / self.spacing_um)
                .round()
                .clamp(0.0, (n - 1) as f64) as usize
        });
        let [x, y, z] = axes;
        (axes, x + n * (y + n * z))
    }

    pub(super) fn sample(&self, position_um: [f64; 3]) -> f64 {
        self.values[self.node(position_um).1]
    }

    pub(super) fn exchange(&mut self, position_um: [f64; 3], consume: f64, secrete: f64) {
        let (axes, index) = self.node(position_um);
        if axes
            .into_iter()
            .all(|axis| (1..self.resolution - 1).contains(&axis))
        {
            self.values[index] = (self.values[index] - consume).max(0.0) + secrete;
        }
    }

    pub(super) fn advance(&mut self) {
        // Supply enters before diffusion so it can spread during this step.
        for (value, source) in self.values.iter_mut().zip(&self.sources) {
            *value += source;
        }
        if self.diffusion_step == 0.0 && self.decay_step == 0.0 {
            return;
        }
        let n = self.resolution;
        let plane = n * n;
        // Separate buffers keep each node's update independent of traversal order.
        let c = &self.values;
        for z in 1..n - 1 {
            for y in 1..n - 1 {
                let row = plane * z + n * y;
                for i in row + 1..row + n - 1 {
                    let center = c[i];
                    // Exact zero on a uniform grid prevents roundoff from triggering arrest.
                    let laplacian = (c[i - 1] - center)
                        + (c[i + 1] - center)
                        + (c[i - n] - center)
                        + (c[i + n] - center)
                        + (c[i - plane] - center)
                        + (c[i + plane] - center);
                    self.next[i] = (center + self.diffusion_step * laplacian
                        - self.decay_step * center)
                        .max(0.0);
                }
            }
        }
        std::mem::swap(&mut self.values, &mut self.next);
    }
}

#[cfg(test)]
#[path = "../tests/unit/field.rs"]
mod tests;
