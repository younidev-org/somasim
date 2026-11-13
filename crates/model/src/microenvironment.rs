//! Geometry shared by input validation and the runtime's region membership queries.

use serde::Deserialize;

/// A named part of the domain. Region surfaces are included in membership.
#[derive(Debug, Deserialize)]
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
    pub fn name(&self) -> &str {
        match self {
            Self::Box { name, .. } | Self::Sphere { name, .. } => name,
        }
    }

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

    /// Check whether an entire sphere (or a point with radius zero) fits.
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
