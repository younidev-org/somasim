//! Validation of model invariants and the biological simulator's capabilities.

mod authored;

use anyhow::{Result, ensure};
use somasim_core::diagnostic::DiagnosticCode;
use somasim_core::limits::{
    MAX_DIVISION_RATIO, MAX_DOMAIN_COORDINATE_UM, MAX_FORCE_COEFFICIENT, MAX_GRID_RESOLUTION,
    MAX_INPUT_CONCENTRATION_UM, MAX_INTERACTION_MARGIN_UM, MIN_CELL_DIAMETER_UM,
    MIN_DIVISION_RATIO, MIN_GRID_RESOLUTION, MIN_INTERACTION_RADIUS_UM, stable_transport,
};
use somasim_model::{FieldBoundaryPolicy, Model, SphericalCoefficients};
use std::{collections::HashSet, ops::Deref};

/// Maximum requested worker count accepted in a model or run override.
pub const MAX_THREADS: u32 = 64;

/// Check the authoring range before the runtime clamps workers to the host budget.
///
/// # Parameters
/// - `requested`: Authored or overridden requested worker count.
///
/// # Returns
/// Success when the request can be passed to runtime budget resolution.
///
/// # Errors
/// Rejects zero and values above the shared worker limit.
pub fn validate_threads(requested: u32) -> Result<()> {
    ensure!(
        (1..=MAX_THREADS).contains(&requested),
        "experiment.threads: expected 1 through {MAX_THREADS}, got {requested}"
    );
    Ok(())
}

/// A model the simulator can execute. The validated fields are read-only.
#[derive(Debug)]
pub struct ValidatedModel {
    model: Model,
    field_supplies: Vec<Vec<ResolvedFieldSupply>>,
    field_rules: Vec<Vec<ResolvedFieldRule>>,
    /// The pinned preset ID and the coefficients selected for this experiment.
    spherical_coefficients: Option<(&'static str, SphericalCoefficients)>,
}

#[derive(Debug)]
pub struct ResolvedFieldSupply {
    pub concentrations: [f64; 2],
    pub regions: Vec<ResolvedRegionalSupply>,
}

#[derive(Debug)]
pub struct ResolvedRegionalSupply {
    pub region_index: usize,
    pub initial_um: Option<f64>,
    pub source_um_per_step: f64,
}

/// Index into the validated field declaration order and resolved per-step rule.
#[derive(Debug)]
pub struct ResolvedFieldRule {
    pub field_index: usize,
    pub consume_per_step: f64,
    pub secrete_per_step: f64,
    pub arrest_below: Option<f64>,
    pub die_below: Option<f64>,
}

impl ValidatedModel {
    /// Read the force coefficients after applying and validating all overrides.
    ///
    /// # Parameters
    /// - `self`: Validated model that owns the resolved settings.
    ///
    /// # Returns
    /// The preset ID and effective coefficients, or `None` for positional contact.
    pub fn spherical_coefficients(&self) -> Option<(&'static str, SphericalCoefficients)> {
        // Copy the fixed settings for execution and run recording.
        self.spherical_coefficients
    }

    /// Read resolved field supplies for a valid condition index. The slice follows field
    /// declaration order so it can be paired directly with field definitions during grid
    /// initialization.
    pub fn field_supplies(&self, condition_index: usize) -> &[ResolvedFieldSupply] {
        &self.field_supplies[condition_index]
    }

    /// Merge the selected condition's overrides with the declared control defaults.
    pub fn controls(&self, condition_index: usize) -> std::collections::BTreeMap<String, f64> {
        let mut controls = self.rules.controls.clone();
        controls.extend(
            self.experiment.conditions[condition_index]
                .control_overrides
                .iter()
                .map(|(name, value)| (name.clone(), *value)),
        );
        controls
    }

    /// Read the field rules for a valid cell type index. The rules contain per-step exchange
    /// amounts in concentration units, ready for the engine’s node update.
    pub fn field_rules(&self, type_index: usize) -> &[ResolvedFieldRule] {
        &self.field_rules[type_index]
    }

    /// Read the field declarations through a single ordered view. The legacy single-field
    /// model is exposed as a one-element slice so execution can use the same indexing as named
    /// fields.
    pub fn fields(&self) -> &[somasim_model::Field] {
        self.environment
            .fields
            .as_deref()
            .unwrap_or(self.environment.field.as_slice())
    }
}

impl Deref for ValidatedModel {
    type Target = Model;

    /// Expose the validated source model through a shared borrow. Keeping access read-only
    /// protects the correspondence between declarations and the resolved arrays built during
    /// validation.
    fn deref(&self) -> &Self::Target {
        &self.model
    }
}

// Bound per-step secretion so accumulation over the maximum run cannot overflow.
const MAX_SECRETION_PER_STEP_UM: f64 = 1e15;
// 1 µM in 1 µm³ is 10⁻⁶ fmol.
const FMOL_PER_MICROMOLAR_CUBIC_MICROMETER: f64 = 1e-6;

const CAPABILITIES: &[&str] = &[
    "mechanics",
    "movement",
    "growth",
    "division",
    "death",
    "diffusion",
    "oxygen_response",
    "field_response",
    "local_interactions",
];

/// Check source model geometry, references, capabilities, and numerical bounds, then resolve
/// data needed by the engine. Use the returned value as the runtime input so execution can
/// address fields and supplies by validated indices.
pub fn validate(model: Model) -> Result<ValidatedModel> {
    let Model {
        environment,
        cells,
        experiment,
        ..
    } = &model;
    for (file, version) in [
        ("environment", environment.schema_version),
        ("cells", cells.schema_version),
        ("experiment", experiment.schema_version),
    ] {
        ensure!(
            version == 1,
            "{file}.schema_version: expected 1, got {version}"
        );
    }
    let [min, max] = environment.bounds_um;
    ensure!(
        min < max && min >= -MAX_DOMAIN_COORDINATE_UM && max <= MAX_DOMAIN_COORDINATE_UM,
        DiagnosticCode::InvalidDomain.error(format_args!("environment.bounds_um: expected increasing bounds within ±{MAX_DOMAIN_COORDINATE_UM}, got [{min}, {max}]"))
    );
    let bounds = [f64::from(min), f64::from(max)];
    let width = f64::from(max - min);
    let mut region_names = HashSet::new();
    for region in &environment.regions {
        unique(&mut region_names, region.name(), "environment.regions")?;
        ensure!(
            region.fits_domain(bounds),
            "environment.regions[{}]: invalid geometry or region outside the domain",
            region.name()
        );
    }
    let region_index = |name: &str| {
        environment
            .regions
            .iter()
            .position(|region| region.name() == name)
    };
    let legacy = environment.field.is_some();
    ensure!(
        legacy != environment.fields.is_some(),
        "environment: specify exactly one of field or fields"
    );
    let fields = environment
        .fields
        .as_deref()
        .unwrap_or(environment.field.as_slice());
    ensure!(
        !fields.is_empty(),
        "environment.fields: expected at least one field"
    );
    number(
        experiment.time_step_min,
        f64::MIN_POSITIVE,
        f64::MAX,
        "experiment.time_step_min",
    )?;
    let dt = experiment.time_step_min;
    // A run owns only one solver and changing thread counts cannot switch it.
    ensure!(
        !experiment.snapshot_contacts || experiment.spherical_mechanics.is_none(),
        "experiment: SnapshotContacts cannot be combined with SphericalMechanics"
    );
    // Validate mechanics before the core receives its infallible step settings.
    let spherical_coefficients = if let Some(settings) = &experiment.spherical_mechanics {
        // Zero allows any nonzero net force to move a cell.
        number(
            settings.adherence,
            0.0,
            f64::MAX,
            "experiment.spherical_mechanics.adherence",
        )?;
        // Require a finite positive displacement cap for every mechanical step.
        number(
            settings.max_displacement_um,
            f64::MIN_POSITIVE,
            f64::MAX,
            "experiment.spherical_mechanics.max_displacement_um",
        )?;
        // Resolve the preset once, then overlay only explicitly authored values.
        let (preset, defaults) = SphericalCoefficients::bundled(settings.preset.as_deref())?;
        // Keep the effective values available for both the solver and the run record.
        let coefficients = SphericalCoefficients {
            // Use the same margin for the force law and spatial cutoff.
            interaction_margin_um: settings
                .interaction_margin_um
                .unwrap_or(defaults.interaction_margin_um),
            // Allow zero to disable the repulsive term.
            repulsion: settings.repulsion.unwrap_or(defaults.repulsion),
            // Allow zero to disable the attractive term.
            attraction: settings.attraction.unwrap_or(defaults.attraction),
        };
        // Bound the range and force magnitudes before squared norms and pair sums.
        for (key, value, upper) in [
            // Use the same physical scale limit as domain coordinates.
            (
                "interaction_margin_um",
                coefficients.interaction_margin_um,
                MAX_INTERACTION_MARGIN_UM,
            ),
            // Bound coefficients so accumulated forces remain safely finite.
            ("repulsion", coefficients.repulsion, MAX_FORCE_COEFFICIENT),
            ("attraction", coefficients.attraction, MAX_FORCE_COEFFICIENT),
        ] {
            // Include the authored field path in validation errors.
            number(
                value,
                0.0,
                upper,
                &format!("experiment.spherical_mechanics.{key}"),
            )?;
        }
        // Preserve the selected preset version even for a fully overridden experiment.
        Some((preset, coefficients))
    } else {
        // No force settings means the original positional contact solver.
        None
    };
    let mut field_names = HashSet::new();
    let mut nodes = 0;
    for field in fields {
        let path = if legacy {
            "environment.field".into()
        } else {
            format!("environment.fields[{}]", field.name)
        };
        unique(&mut field_names, &field.name, &path)?;
        // The legacy oxygen supply format always declares a fixed face concentration.
        ensure!(
            !legacy || field.boundary_policy == FieldBoundaryPolicy::FixedConcentration,
            "{path}.boundary_policy: zero_flux requires environment.fields"
        );
        ensure!(
            (MIN_GRID_RESOLUTION..=MAX_GRID_RESOLUTION).contains(&field.resolution),
            DiagnosticCode::InvalidGridGeometry.error(format_args!("{path}.resolution: expected {MIN_GRID_RESOLUTION} to {MAX_GRID_RESOLUTION}, got {}", field.resolution))
        );
        nodes += u64::from(field.resolution).pow(3);
        number(
            field.diffusion_um2_per_min,
            0.0,
            f64::MAX,
            &format!("{path}.diffusion_um2_per_min"),
        )?;
        number(
            field.decay_per_min,
            0.0,
            f64::MAX,
            &format!("{path}.decay_per_min"),
        )?;
        let spacing = width / f64::from(field.resolution - 1);
        let diffusion_step = field.diffusion_um2_per_min * dt / spacing.powi(2);
        ensure!(
            stable_transport(diffusion_step, field.decay_per_min * dt),
            DiagnosticCode::UnstableTransport.error(format_args!(
                "{path}.diffusion_um2_per_min: unstable diffusion/decay at this resolution and time_step_min"
            ))
        );
    }
    // shortcut: cap both grid buffers at the existing maximum single-grid allocation.
    const MAX_FIELD_NODES: u64 = (MAX_GRID_RESOLUTION as u64).pow(3);
    ensure!(
        nodes <= MAX_FIELD_NODES,
        "environment.fields: at most {MAX_FIELD_NODES} total grid nodes"
    );
    ensure!(
        experiment.seed > 0,
        "experiment.seed: expected a positive seed"
    );
    if let Some(threads) = experiment.threads {
        validate_threads(threads)?;
    }
    ensure!(
        experiment.steps > 0
            && (1..=experiment.steps).contains(&experiment.snapshot_interval)
            && (f64::from(experiment.steps) * dt).is_finite(),
        "experiment: expected finite positive duration and snapshot_interval between 1 and steps"
    );

    let mut declared = HashSet::new();
    for capability in &experiment.capabilities {
        ensure!(
            CAPABILITIES.contains(&capability.as_str()),
            "experiment.capabilities: unsupported capability {capability}"
        );
        ensure!(
            declared.insert(capability.as_str()),
            "experiment.capabilities: duplicate capability {capability}"
        );
    }
    let require = |capability: &str, path: &str| {
        ensure!(
            declared.contains(capability),
            "{path}: declare capability {capability} in experiment"
        );
        Ok(())
    };
    require("mechanics", "environment.bounds_um")?;
    require("diffusion", "environment.field")?;

    let mut ids = HashSet::new();
    ensure!(
        !experiment.conditions.is_empty(),
        "experiment.conditions: expected at least one condition"
    );
    let mut field_supplies = Vec::new();
    for condition in &experiment.conditions {
        let path = format!("experiment.conditions[{}]", condition.id);
        unique(&mut ids, &condition.id, &path)?;
        // Keep overrides tied to existing rules so a condition changes only the probability.
        for (cell_type, &probability) in &condition.kill_probability_overrides {
            let key = format!("{path}.kill_probability_overrides.{cell_type}");
            ensure!(
                cells
                    .types
                    .iter()
                    .any(|cell| cell.id == *cell_type && cell.interaction.is_some()),
                "{key}: expected an existing cell type with an interaction"
            );
            number(probability, 0.0, 1.0, &key)?;
        }
        let supplies = if legacy {
            ensure!(
                condition.fields.is_none(),
                "{path}: use legacy oxygen values with environment.field"
            );
            vec![ResolvedFieldSupply {
                concentrations: [
                    condition
                        .initial_oxygen_um
                        .ok_or_else(|| anyhow::anyhow!("{path}: missing initial_oxygen_um"))?,
                    condition
                        .boundary_oxygen_um
                        .ok_or_else(|| anyhow::anyhow!("{path}: missing boundary_oxygen_um"))?,
                ],
                regions: Vec::new(),
            }]
        } else {
            ensure!(
                condition.initial_oxygen_um.is_none() && condition.boundary_oxygen_um.is_none(),
                "{path}: use named field supplies with environment.fields"
            );
            let supplied = condition
                .fields
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("{path}: missing fields"))?;
            ensure!(
                supplied.len() == fields.len(),
                "{path}.fields: supply every declared field exactly once"
            );
            fields
                .iter()
                .map(|field| {
                    let supply = supplied
                        .get(&field.name)
                        .ok_or_else(|| anyhow::anyhow!("{path}.fields: missing {}", field.name))?;
                    let mut seen = HashSet::new();
                    let mut total_source = 0.0;
                    let regions = supply.regions.iter().map(|entry| {
                        let path = format!("{path}.fields.{}.regions[{}]", field.name, entry.region);
                        let index = region_index(&entry.region).ok_or_else(|| anyhow::anyhow!("{path}: unknown region"))?;
                        ensure!(seen.insert(index), "{path}: duplicate region");
                        if let Some(value) = entry.initial_um {
                            number(value, 0.0, MAX_INPUT_CONCENTRATION_UM, &format!("{path}.initial_um"))?;
                        }
                        number(entry.source_um_per_min, 0.0, f64::MAX, &format!("{path}.source_um_per_min"))?;
                        let source_um_per_step = entry.source_um_per_min * dt;
                        total_source += source_um_per_step;
                        ensure!(total_source <= MAX_SECRETION_PER_STEP_UM, "{path}: combined regional source per step must be at most {MAX_SECRETION_PER_STEP_UM}");
                        Ok(ResolvedRegionalSupply { region_index: index, initial_um: entry.initial_um, source_um_per_step })
                    }).collect::<Result<Vec<_>>>()?;
                    // Require an explicit reservoir only for fixed concentration.
                    let boundary = match (field.boundary_policy, supply.boundary_um) {
                        (FieldBoundaryPolicy::FixedConcentration, Some(value)) => value,
                        (FieldBoundaryPolicy::FixedConcentration, None) => anyhow::bail!(
                            "{path}.fields.{}.boundary_um: required for fixed_concentration", field.name
                        ),
                        (FieldBoundaryPolicy::ZeroFlux, None) => supply.initial_um,
                        (FieldBoundaryPolicy::ZeroFlux, Some(_)) => anyhow::bail!(
                            "{path}.fields.{}.boundary_um: omit for zero_flux", field.name
                        ),
                    };
                    Ok(ResolvedFieldSupply { concentrations: [supply.initial_um, boundary], regions })
                })
                .collect::<Result<Vec<_>>>()?
        };
        for (field, supply) in fields.iter().zip(&supplies) {
            let [initial, boundary] = supply.concentrations;
            number(
                initial,
                0.0,
                MAX_INPUT_CONCENTRATION_UM,
                &format!("{path}.{}.initial", field.name),
            )
            .map_err(|error| DiagnosticCode::InvalidInitialConcentration.error(error))?;
            number(
                boundary,
                0.0,
                MAX_INPUT_CONCENTRATION_UM,
                &format!("{path}.{}.boundary", field.name),
            )
            .map_err(|error| DiagnosticCode::InvalidBoundaryConcentration.error(error))?;
        }
        field_supplies.push(supplies);
    }
    let mut field_rules = Vec::new();
    let mut types = HashSet::new();
    for cell in &cells.types {
        let path = format!("cells.types[{}]", cell.id);
        unique(&mut types, &cell.id, "cells.types")?;
        let number_at =
            |value, min, max, key: &str| number(value, min, max, &format!("{path}.{key}"));
        number_at(cell.diameter_um, MIN_CELL_DIAMETER_UM, width, "diameter_um")?;
        number_at(cell.movement_um, 0.0, width, "movement_um")?;
        number_at(cell.growth_um3_per_min, 0.0, f64::MAX, "growth_um3_per_min")?;
        ensure!(
            (cell.growth_um3_per_min * dt).is_finite(),
            "{path}.growth_um3_per_min: growth per step must be finite"
        );
        if cell.movement_um > 0.0 {
            require("movement", &path)?;
        }
        if cell.growth_um3_per_min > 0.0 {
            require("growth", &path)?;
        }
        if let Some(diameter) = cell.divide_at_um {
            require("division", &path)?;
            number_at(diameter, cell.diameter_um, width, "divide_at_um")?;
        }
        // An explicit event requires an enabled division threshold.
        if let Some(rule) = &cell.division {
            // Reject unused settings so authored intent matches execution.
            ensure!(
                cell.divide_at_um.is_some(),
                "{path}.division requires divide_at_um"
            );
            // Bound extreme ratios so both shares retain representable positive volume.
            number_at(
                rule.daughter_to_parent_ratio,
                MIN_DIVISION_RATIO,
                MAX_DIVISION_RATIO,
                "division.daughter_to_parent_ratio",
            )?;
            // A fixed direction must be finite and nonzero before runtime normalization.
            ensure!(
                rule.axis.is_none_or(
                    |axis| axis.iter().all(|v| v.is_finite()) && axis.iter().any(|&v| v != 0.0)
                ),
                "{path}.division.axis: expected a finite nonzero vector"
            );
        }
        // Directed motion uses the same movement capability as isotropic motion.
        if let Some(rule) = &cell.chemotaxis {
            // Reject unsupported experiments and bound displacement per transition.
            require("movement", &path)?;
            number_at(rule.movement_um, 0.0, width, "chemotaxis.movement_um")?;
            // Resolve only to a declared scalar field.
            ensure!(
                fields.iter().any(|field| field.name == rule.field),
                "{path}.chemotaxis.field: unknown field {}",
                rule.field
            );
        }
        let mut rules = Vec::new();
        if let Some(rule) = &cell.oxygen {
            ensure!(
                legacy,
                "{path}.oxygen: use field_rules with environment.fields"
            );
            require("oxygen_response", &path)?;
            rules.push((
                0,
                [Some(rule.consume_um_per_min), None],
                [None, None],
                Some(rule.arrest_below_um),
                rule.die_below_um,
            ));
        }
        if !cell.field_rules.is_empty() {
            ensure!(cell.oxygen.is_none(), "{path}: use oxygen or field_rules");
            require("field_response", &path)?;
            let mut targets = HashSet::new();
            for rule in &cell.field_rules {
                let index = fields
                    .iter()
                    .position(|field| field.name == rule.field)
                    .ok_or_else(|| {
                        anyhow::anyhow!("{path}.field_rules: unknown field {}", rule.field)
                    })?;
                ensure!(
                    targets.insert(index),
                    "{path}.field_rules: duplicate field {}",
                    rule.field
                );
                rules.push((
                    index,
                    [rule.consume_um_per_min, rule.consume_fmol_per_min],
                    [rule.secrete_um_per_min, rule.secrete_fmol_per_min],
                    rule.arrest_below_um,
                    rule.die_below_um,
                ));
            }
        }
        field_rules.push(
            rules
                .into_iter()
                .map(|(index, consume, secrete, arrest, die)| {
                    let rule = format!("field_rules[{}]", fields[index].name);
                    let spacing_um = width / f64::from(fields[index].resolution - 1);
                    // A node represents one spacing-cubed volume for amount-based exchange.
                    let fmol_per_um = spacing_um.powi(3) * FMOL_PER_MICROMOLAR_CUBIC_MICROMETER;
                    let exchange = |[concentration, amount]: [Option<f64>; 2], verb| {
                        ensure!(
                            concentration.is_none() || amount.is_none(),
                            "{path}.{rule}: use only one of {verb}_um_per_min and {verb}_fmol_per_min"
                        );
                        let (rate, units, divisor) = match amount {
                            Some(rate) => (rate, "fmol", fmol_per_um),
                            None => (concentration.unwrap_or_default(), "um", 1.0),
                        };
                        let key = format!("{rule}.{verb}_{units}_per_min");
                        number_at(rate, 0.0, f64::MAX, &key)?;
                        let per_step = rate * dt / divisor;
                        ensure!(per_step.is_finite(), "{path}.{key}: exchange per step must be finite after unit conversion");
                        Ok(per_step)
                    };
                    let consume_per_step = exchange(consume, "consume")?;
                    let secrete_per_step = exchange(secrete, "secrete")?;
                    ensure!(
                        secrete_per_step <= MAX_SECRETION_PER_STEP_UM,
                        "{path}.{rule}: converted secretion must be at most {MAX_SECRETION_PER_STEP_UM} µM per step"
                    );
                    if let Some(threshold) = arrest {
                        number_at(threshold, 0.0, MAX_INPUT_CONCENTRATION_UM, &format!("{rule}.arrest_below_um"))?;
                    }
                    if let Some(threshold) = die {
                        require("death", &path)?;
                        number_at(
                            threshold,
                            0.0,
                            arrest.unwrap_or(MAX_INPUT_CONCENTRATION_UM),
                            &format!("{rule}.die_below_um"),
                        )?;
                    }
                    Ok(ResolvedFieldRule {
                        field_index: index,
                        consume_per_step,
                        secrete_per_step,
                        arrest_below: arrest,
                        die_below: die,
                    })
                })
                .collect::<Result<Vec<_>>>()?,
        );
        if let Some(rule) = &cell.interaction {
            require("local_interactions", &path)?;
            require("death", &path)?;
            number_at(
                rule.radius_um,
                MIN_INTERACTION_RADIUS_UM,
                width,
                "interaction.radius_um",
            )?;
            number_at(
                rule.kill_probability,
                0.0,
                1.0,
                "interaction.kill_probability",
            )?;
            ensure!(
                cells.types.iter().any(|cell| cell.id == rule.target_type),
                "{path}.interaction.target_type: unknown type {}",
                rule.target_type
            );
        }
    }
    ids.clear();
    ensure!(
        !cells.populations.is_empty(),
        "cells.populations: expected at least one population"
    );
    for (index, population) in cells.populations.iter().enumerate() {
        let path = format!("cells.populations[{index}]");
        unique(&mut ids, &population.id, &path)?;
        ensure!(
            types.contains(population.cell_type.as_str()),
            "{path}.cell_type: unknown cell type {}",
            population.cell_type
        );
        ensure!(
            (1..=1_000_000).contains(&population.count),
            "{path}.count: expected 1 to 1000000"
        );
        let region = population
            .region
            .as_ref()
            .map(|name| {
                region_index(name)
                    .map(|slot| &environment.regions[slot])
                    .ok_or_else(|| anyhow::anyhow!("{path}.region: unknown region {name}"))
            })
            .transpose()?;
        let diameter = cells
            .types
            .iter()
            .find(|cell| cell.id == population.cell_type)
            .expect("validated type")
            .diameter_um;
        validate_seed(
            population.center_um,
            population.radius_um,
            bounds,
            region,
            diameter,
            &path,
        )?;
        for condition in experiment
            .conditions
            .iter()
            .filter(|condition| condition.seed_overrides.contains_key(&population.id))
        {
            let (center, radius) = condition.seed_geometry(population);
            validate_seed(
                center,
                radius,
                bounds,
                region,
                diameter,
                &format!(
                    "conditions[{}].SeedPopulation {}",
                    condition.id, population.id
                ),
            )?;
        }
    }
    for condition in &experiment.conditions {
        for name in condition.seed_overrides.keys() {
            ensure!(
                ids.contains(name.as_str()),
                "condition {}: unknown seed population {name}",
                condition.id
            );
        }
    }
    ensure!(
        model.rules.controls.values().all(|value| value.is_finite()),
        "control defaults must be finite"
    );
    for condition in &experiment.conditions {
        for (name, value) in &condition.control_overrides {
            ensure!(
                model.rules.controls.contains_key(name) && value.is_finite(),
                "condition {}: invalid control override {name}",
                condition.id
            );
        }
    }
    authored::validate(&model.rules, cells, fields.len(), width)?;
    authored::measurements(&model, fields.len())?;
    Ok(ValidatedModel {
        model,
        field_supplies,
        field_rules,
        spherical_coefficients,
    })
}

/// Check default and overridden founder geometry against the same domain and region.
/// The region includes cell radius because founders must fit before mechanics runs.
fn validate_seed(
    center: [f64; 3],
    radius: f64,
    [min, max]: [f64; 2],
    region: Option<&somasim_model::Region>,
    diameter: f64,
    path: &str,
) -> Result<()> {
    number(radius, 0.0, (max - min) / 2.0, &format!("{path}.radius_um"))?;
    ensure!(
        center
            .iter()
            .all(|coordinate| coordinate - radius >= min && coordinate + radius <= max),
        "{path}.center_um: the seeded sphere must fit inside bounds_um"
    );
    if let Some(region) = region {
        ensure!(
            region.contains_sphere(center, radius + diameter / 2.0),
            "{path}.region: the seeded sphere plus cell radius must fit inside {}",
            region.name()
        );
    }
    Ok(())
}

/// Check a finite numeric value against inclusive limits and attach the source field path to
/// failures. Use for model parameters whose endpoints are valid.
fn number(value: f64, min: f64, max: f64, path: &str) -> Result<()> {
    ensure!(
        value.is_finite() && (min..=max).contains(&value),
        "{path}: expected a finite value between {min} and {max}, got {value}"
    );
    Ok(())
}

// Restrict IDs before they reach filenames and CSV headers.
/// Validate names before they are reused in filenames and CSV headers. The restricted alphabet
/// keeps exported paths and column names predictable.
fn identifier(value: &str, path: &str) -> Result<()> {
    ensure!(
        !value.is_empty()
            && value.len() <= 64
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')),
        "{path}: expected an ID with 1–64 ASCII letters, digits, underscores, or hyphens"
    );
    Ok(())
}

/// Validate and register a name in its declaration namespace. Use a separate set for each
/// namespace so duplicate declarations fail where their references would otherwise be
/// ambiguous.
fn unique<'a>(ids: &mut HashSet<&'a str>, value: &'a str, path: &str) -> Result<()> {
    identifier(value, path)?;
    ensure!(ids.insert(value), "{path}: duplicate ID {value}");
    Ok(())
}
