//! Scalar concentration on a regular cubic grid, with positions in µm and concentrations in µM.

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
    /// Supply [interior, boundary] concentrations, D*dt/h² and decay*dt.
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

    /// Set initial concentrations and accumulate sources at matching interior nodes.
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

    pub fn geometry(&self) -> (f64, f64, usize) {
        (self.min_um, self.spacing_um, self.resolution)
    }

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
        for (value, source) in self.values.iter_mut().zip(&self.sources) {
            *value += source;
        }
        if self.diffusion_step == 0.0 && self.decay_step == 0.0 {
            return;
        }
        let n = self.resolution;
        let plane = n * n;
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
mod tests {
    use super::*;

    #[test]
    fn regional_overrides_follow_order_and_sources_add_only_at_interior_nodes() {
        let mut grid = ScalarField::new([0.0, 4.0], 5, [0.0, 10.0], 0.0, 0.0).unwrap();
        grid.configure_region(|[x, _, _]| x <= 2.0, Some(1.0), 2.0);
        grid.configure_region(|p| p == [2.0; 3], Some(3.0), 4.0);
        grid.configure_region(|_| false, Some(9.0), 5.0);
        assert_eq!(grid.sample([2.0; 3]), 3.0);
        grid.advance();
        assert_eq!(grid.sample([2.0; 3]), 9.0);
        assert_eq!(grid.sample([1.0, 2.0, 2.0]), 3.0);
        assert_eq!(grid.sample([3.0, 2.0, 2.0]), 0.0);
        assert_eq!(grid.sample([0.0, 2.0, 2.0]), 10.0);
    }

    #[test]
    fn diffusion_preserves_uniform_concentration() {
        let mut field = ScalarField::new([0.0, 4.0], 5, [40.0, 40.0], 0.002, 0.0).unwrap();
        field.advance();
        assert_eq!(field.range_um(), [40.0, 40.0]);
    }

    #[test]
    fn diffusion_moves_a_gradient_and_preserves_fixed_faces() {
        let mut field = ScalarField::new([0.0, 4.0], 5, [10.0, 0.0], 0.1, 0.05).unwrap();
        field.advance();
        // Center has six interior neighbors. The interior corner has three fixed neighbors.
        assert!((field.sample([2.0; 3]) - 9.5).abs() < 1e-12);
        assert!((field.sample([1.0; 3]) - 6.5).abs() < 1e-12);
        assert_eq!(field.sample([0.0, 2.0, 2.0]), 0.0);
    }

    #[test]
    fn diffusion_spreads_an_impulse_to_all_six_axis_neighbors() {
        let mut field = ScalarField::new([0.0, 4.0], 5, [0.0, 0.0], 0.125, 0.0).unwrap();
        let (_, center) = field.node([2.0; 3]);
        field.values[center] = 8.0;
        field.advance();
        assert_eq!(field.sample([2.0; 3]), 2.0);
        for axis in 0..3 {
            for coordinate in [1.0, 3.0] {
                let mut position = [2.0; 3];
                position[axis] = coordinate;
                assert_eq!(field.sample(position), 1.0, "at {position:?}");
            }
        }
        assert_eq!(field.sample([1.0, 1.0, 2.0]), 0.0);
    }

    #[test]
    fn uptake_decrements_only_the_sampled_interior_node_and_clamps_at_zero() {
        let mut field = ScalarField::new([0.0, 4.0], 5, [10.0, 40.0], 0.0, 0.0).unwrap();
        field.exchange([1.2; 3], 2.0, 0.0);
        assert_eq!(field.sample([1.0; 3]), 8.0);
        assert_eq!(field.sample([2.0; 3]), 10.0);
        field.exchange([1.0; 3], 12.0, 0.0);
        field.exchange([0.0; 3], 12.0, 0.0);
        assert_eq!(field.sample([1.0; 3]), 0.0);
        assert_eq!(field.sample([0.0; 3]), 40.0);
    }

    #[test]
    fn rejects_unstable_diffusion_and_decay_together() {
        assert!(ScalarField::new([0.0, 4.0], 5, [40.0, 40.0], 0.15, 0.2).is_err());
    }
}
