//! Geometry shared by input validation and the runtime's region membership queries.

use serde::{Deserialize, Serialize};

/// A named part of the domain. Region surfaces are included in membership.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "shape", rename_all = "snake_case", deny_unknown_fields)]
pub enum Region {
    Box {
        name: String,
        min_um: [f64; 3],
        max_um: [f64; 3],
    },
    Sphere {
        name: String,
        center_um: [f64; 3],
        radius_um: f64,
    },
}

impl Region {
    /// Return the authored name used to resolve region references. Both shape variants share
    /// this lookup so callers can resolve names before handling geometry.
    pub fn name(&self) -> &str {
        match self {
            Self::Box { name, .. } | Self::Sphere { name, .. } => name,
        }
    }

    /// Check a region against the same cubic bounds on all three axes. Use during validation
    /// before accepting named seed and field references. A region can touch a domain face and
    /// must have positive extent.
    pub fn fits_domain(&self, [min, max]: [f64; 2]) -> bool {
        match self {
            Self::Box { min_um, max_um, .. } => min_um
                .iter()
                .zip(max_um)
                .all(|(&lo, &hi)| min <= lo && lo < hi && hi <= max),
            Self::Sphere {
                center_um,
                radius_um,
                ..
            } => {
                radius_um.is_finite()
                    && *radius_um > 0.0
                    && center_um
                        .iter()
                        .all(|x| min <= x - radius_um && x + radius_um <= max)
            }
        }
    }

    /// Test point membership with the same closed-surface rule used for seed volumes. Use this
    /// for field nodes so a node exactly on a region boundary is included.
    pub fn contains_point(&self, point: [f64; 3]) -> bool {
        self.contains_sphere(point, 0.0)
    }

    /// Test whether a sphere of nonnegative radius fits entirely inside the region, including
    /// tangency. For population seeding, pass the sum of the center-distribution radius and
    /// the founder radius to account for every possible founder position.
    pub fn contains_sphere(&self, center: [f64; 3], radius: f64) -> bool {
        match self {
            Self::Box { min_um, max_um, .. } => {
                (0..3).all(|i| min_um[i] <= center[i] - radius && center[i] + radius <= max_um[i])
            }
            Self::Sphere {
                center_um,
                radius_um,
                ..
            } => {
                let distance_squared: f64 = center
                    .iter()
                    .zip(center_um)
                    .map(|(a, b)| (a - b).powi(2))
                    .sum();
                let clearance = radius_um - radius;
                clearance >= 0.0 && distance_squared <= clearance.powi(2)
            }
        }
    }
}
