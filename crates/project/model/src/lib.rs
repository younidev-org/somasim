//! Typed SomaSim inputs shared by the language, validator, and runtime.

mod measurements;
mod microenvironment;

/// Compiled authored type definitions and rules.
pub mod rules;

pub use measurements::{CountScope, CountTarget, Measurement, MeasurementKind};
pub use microenvironment::Region;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Parsed model. Pass this through the validator before generating engine code.
#[derive(Debug)]
pub struct Model {
    pub environment: Environment,
    pub cells: Cells,
    /// Authored types and rule instructions aligned with the native type table.
    pub rules: rules::RuleProgram,
    pub experiment: Experiment,
    /// Ordered observations requested at completed result samples.
    pub measurements: Vec<Measurement>,
}

/// A cube with the same lower and upper bound on all three axes.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Environment {
    pub schema_version: u32,
    pub bounds_um: [i32; 2],
    pub field: Option<Field>,
    pub fields: Option<Vec<Field>>,
    #[serde(default)]
    pub regions: Vec<Region>,
}

/// A named concentration field in micromolar on a cubic grid.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub name: String,
    pub resolution: u32,
    pub diffusion_um2_per_min: f64,
    pub decay_per_min: f64,
    /// Face behavior for this field in every condition. Older models omit it.
    #[serde(default)]
    pub boundary_policy: FieldBoundaryPolicy,
}

/// Selects the field boundary rule independently of the condition's concentrations.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FieldBoundaryPolicy {
    /// Hold all face nodes at the condition's prescribed concentration.
    #[default]
    FixedConcentration,
    /// Evolve face nodes while preventing transport across the outer faces.
    ZeroFlux,
}

/// Reusable types and their starting populations.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cells {
    pub schema_version: u32,
    pub types: Vec<CellType>,
    pub populations: Vec<Population>,
}

/// Movement distance is per step. Growth is a volume rate.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CellType {
    pub id: String,
    pub diameter_um: f64,
    #[serde(default)]
    pub movement_um: f64,
    #[serde(default)]
    pub growth_um3_per_min: f64,
    pub divide_at_um: Option<f64>,
    /// Optional BioDynaMo-style division event settings.
    pub division: Option<Division>,
    /// Optional movement toward higher concentration in a named field.
    pub chemotaxis: Option<Chemotaxis>,
    pub oxygen: Option<OxygenResponse>,
    #[serde(default)]
    pub field_rules: Vec<FieldResponse>,
    pub interaction: Option<Interaction>,
}

/// Authored settings for asymmetric spherical division and initial placement.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Division {
    /// Daughter volume divided by retained parent volume, dimensionless.
    pub daughter_to_parent_ratio: f64,
    /// Optional fixed axis in world coordinates. Omit it for a seeded isotropic axis.
    pub axis: Option<[f64; 3]>,
}

/// Authored movement along a named scalar concentration gradient.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chemotaxis {
    /// Name of the field sensed before exchange.
    pub field: String,
    /// Directed movement distance in µm per step for a nonzero gradient.
    pub movement_um: f64,
}

/// Oxygen concentrations are in micromolar. Death takes precedence over arrest.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OxygenResponse {
    pub consume_um_per_min: f64,
    pub arrest_below_um: f64,
    pub die_below_um: Option<f64>,
}

/// Local exchange rates in concentration or amount units, with micromolar thresholds.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldResponse {
    pub field: String,
    pub consume_um_per_min: Option<f64>,
    pub secrete_um_per_min: Option<f64>,
    pub consume_fmol_per_min: Option<f64>,
    pub secrete_fmol_per_min: Option<f64>,
    pub arrest_below_um: Option<f64>,
    pub die_below_um: Option<f64>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldSupply {
    pub initial_um: f64,
    /// Required for fixed concentration and omitted for zero flux.
    pub boundary_um: Option<f64>,
    #[serde(default)]
    pub regions: Vec<RegionalSupply>,
}

/// A concentration override or source at nodes writable under the field's boundary policy.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegionalSupply {
    pub region: String,
    pub initial_um: Option<f64>,
    #[serde(default)]
    pub source_um_per_min: f64,
}

/// Per-neighbor chance to remove a cell of the target type on each step.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Interaction {
    pub target_type: String,
    pub radius_um: f64,
    pub kill_probability: f64,
}

/// A seeded, uniformly sampled sphere of cells.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Population {
    pub id: String,
    pub cell_type: String,
    pub count: u32,
    pub region: Option<String>,
    pub center_um: [f64; 3],
    pub radius_um: f64,
}

/// Shared execution settings and named conditions.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Experiment {
    pub schema_version: u32,
    pub seed: u32,
    /// Explicit worker cap. Omission uses every CPU available to the runtime.
    pub threads: Option<u32>,
    pub time_step_min: f64,
    pub steps: u32,
    pub snapshot_interval: u32,
    pub capabilities: Vec<String>,
    /// Optional force solver settings. Omission selects positional relaxation.
    pub spherical_mechanics: Option<SphericalMechanics>,
    /// Select snapshot overlap relaxation in the absence of the force solver.
    #[serde(default)]
    pub snapshot_contacts: bool,
    pub conditions: Vec<Condition>,
}

/// Experiment-wide overrides for a bundled spherical mechanics preset.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SphericalMechanics {
    /// Bundled preset ID. Omission selects the original BioDynaMo coefficients.
    pub preset: Option<String>,
    /// Optional extension of each physical radius in µm.
    pub interaction_margin_um: Option<f64>,
    /// Optional repulsion coefficient in model force units per µm.
    pub repulsion: Option<f64>,
    /// Optional attraction coefficient in model force units per µm.
    pub attraction: Option<f64>,
    /// Strict net force threshold for mechanical motion, in model force units.
    pub adherence: f64,
    /// Maximum mechanical displacement in µm per step.
    pub max_displacement_um: f64,
}

/// Fully resolved force coefficients shared by the validator and run metadata.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SphericalCoefficients {
    /// Extension of each physical radius in µm.
    pub interaction_margin_um: f64,
    /// Repulsion coefficient in model force units per µm.
    pub repulsion: f64,
    /// Attraction coefficient in model force units per µm.
    pub attraction: f64,
}

impl SphericalCoefficients {
    /// Load a bundled preset by versioned ID. Embedding the data keeps installed
    /// builds reproducible and lets experiments override its values at runtime.
    ///
    /// # Parameters
    /// - `preset`: Versioned preset ID, or `None` for the original preset.
    ///
    /// # Returns
    /// Canonical preset ID and its coefficients before experiment overrides.
    ///
    /// # Errors
    /// Returns an error for unknown IDs or malformed bundled data.
    pub fn bundled(preset: Option<&str>) -> Result<(&'static str, Self)> {
        // Keep the implicit default pinned for older experiment files.
        let name = preset.unwrap_or("biodynamo-sphere-v1");
        // Explicit dispatch keeps authored names out of filesystem paths.
        match name {
            // Compile the preset into the binary and decode it when resolving a run.
            "biodynamo-sphere-v1" => Ok((
                // Record the canonical version even when the model omitted it.
                "biodynamo-sphere-v1",
                // Use the checked-in data as the single source of preset defaults.
                toml::from_str(include_str!(
                    // Share the same defaults between CLI and Studio.
                    "../../../../library/mechanics/biodynamo-sphere-v1.toml"
                ))?,
            )),
            // Reject typos and unsupported versions before starting a run.
            _ => anyhow::bail!("unknown spherical mechanics preset {name}"),
        }
    }
}

/// Optional changes to a founder sphere for a single condition.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeedOverride {
    /// Replacement center in physical x, y, z order, in µm.
    pub center_um: Option<[f64; 3]>,
    /// Replacement founder radius in µm.
    pub radius_um: Option<f64>,
}

/// Named experimental settings applied to a shared set of populations.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    pub id: String,
    pub initial_oxygen_um: Option<f64>,
    pub boundary_oxygen_um: Option<f64>,
    pub fields: Option<BTreeMap<String, FieldSupply>>,
    /// Per-attempt killing probability overrides keyed by attacking cell type.
    /// Omitted types retain their probability from the shared cell definition.
    #[serde(default)]
    pub kill_probability_overrides: BTreeMap<String, f64>,
    /// Placement changes keyed by founder population. Counts and traversal order stay fixed.
    #[serde(default)]
    pub seed_overrides: BTreeMap<String, SeedOverride>,
    /// Overrides of dimensionless controls for this condition.
    #[serde(default)]
    pub control_overrides: BTreeMap<String, f64>,
}

impl Condition {
    /// Merge condition and population geometry for both validation and initialization.
    ///
    /// # Parameters
    /// - `self`: Condition selecting a matched founder layout.
    /// - `population`: Population carrying the default geometry.
    ///
    /// # Returns
    /// The effective center and radius in micrometers.
    pub fn seed_geometry(&self, population: &Population) -> ([f64; 3], f64) {
        let replacement = self.seed_overrides.get(&population.id);
        (
            replacement
                .and_then(|seed| seed.center_um)
                .unwrap_or(population.center_um),
            replacement
                .and_then(|seed| seed.radius_um)
                .unwrap_or(population.radius_um),
        )
    }
}
