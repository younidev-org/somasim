//! Validation of model invariants and the pinned BioDynaMo adapter's capabilities.

use anyhow::{Result, ensure};
use somasim_model::Model;
use std::{collections::HashSet, ops::Deref};

/// A model that the adapter can generate. The validated fields are read-only.
#[derive(Debug)]
pub struct ValidatedModel(Model);

impl Deref for ValidatedModel {
    type Target = Model;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

const CAPABILITIES: &[&str] = &[
    "mechanics",
    "movement",
    "growth",
    "division",
    "death",
    "diffusion",
    "oxygen_response",
    "local_interactions",
];

/// Reject unsupported capabilities and invalid values before generating C++.
pub fn validate(model: Model) -> Result<ValidatedModel> {
    let Model {
        environment,
        cells,
        experiment,
    } = &model;
    for (file, version) in [
        ("environment.yaml", environment.schema_version),
        ("cells.yaml", cells.schema_version),
        ("experiment.yaml", experiment.schema_version),
    ] {
        ensure!(
            version == 1,
            "{file}.schema_version: expected 1, got {version}"
        );
    }
    let [min, max] = environment.bounds_um;
    ensure!(
        min < max && min >= -1_000_000 && max <= 1_000_000,
        "environment.yaml.bounds_um: expected increasing bounds within ±1000000"
    );
    let width = f64::from(max - min);
    let field = &environment.field;
    identifier(&field.name, "environment.yaml.field.name")?;
    ensure!(
        (3..=256).contains(&field.resolution),
        "environment.yaml.field.resolution: expected 3 to 256"
    );
    number(
        field.diffusion_um2_per_min,
        0.0,
        f64::MAX,
        "environment.yaml.field.diffusion_um2_per_min",
    )?;
    number(
        field.decay_per_min,
        0.0,
        f64::MAX,
        "environment.yaml.field.decay_per_min",
    )?;
    number(
        experiment.time_step_min,
        f64::MIN_POSITIVE,
        f64::MAX,
        "experiment.yaml.time_step_min",
    )?;
    let spacing = width / f64::from(field.resolution - 1);
    let dt = experiment.time_step_min;
    let diffusion_step = field.diffusion_um2_per_min * dt / spacing.powi(2);
    ensure!(
        diffusion_step < 1.0 / 6.0 && 6.0 * diffusion_step + field.decay_per_min * dt <= 1.0,
        "environment.yaml.field.diffusion_um2_per_min: unstable diffusion/decay at this resolution and time_step_min"
    );
    ensure!(
        experiment.seed > 0,
        "experiment.yaml.seed: zero requests a nondeterministic seed in ROOT"
    );
    ensure!(
        (1..=256).contains(&experiment.threads),
        "experiment.yaml.threads: expected 1 to 256"
    );
    ensure!(
        experiment.steps > 0
            && (1..=experiment.steps).contains(&experiment.snapshot_interval)
            && (f64::from(experiment.steps) * dt).is_finite(),
        "experiment.yaml: expected finite positive duration and snapshot_interval between 1 and steps"
    );

    let mut declared = HashSet::new();
    for capability in &experiment.capabilities {
        ensure!(
            CAPABILITIES.contains(&capability.as_str()),
            "experiment.yaml.capabilities: unsupported capability {capability}"
        );
        ensure!(
            declared.insert(capability.as_str()),
            "experiment.yaml.capabilities: duplicate capability {capability}"
        );
    }
    let require = |capability: &str, path: &str| {
        ensure!(
            declared.contains(capability),
            "{path}: declare capability {capability} in experiment.yaml"
        );
        Ok(())
    };
    require("mechanics", "environment.yaml.bounds_um")?;
    require("diffusion", "environment.yaml.field")?;

    let mut ids = HashSet::new();
    ensure!(
        !experiment.conditions.is_empty(),
        "experiment.yaml.conditions: expected at least one condition"
    );
    for condition in &experiment.conditions {
        unique(&mut ids, &condition.id, "experiment.yaml.conditions")?;
        number(
            condition.initial_oxygen_um,
            0.0,
            1e15,
            "experiment.yaml.conditions.initial_oxygen_um",
        )?;
        number(
            condition.boundary_oxygen_um,
            0.0,
            1e15,
            "experiment.yaml.conditions.boundary_oxygen_um",
        )?;
    }
    let mut types = HashSet::new();
    for cell in &cells.types {
        let path = format!("cells.yaml.types[{}]", cell.id);
        unique(&mut types, &cell.id, "cells.yaml.types")?;
        let number_at = |value, min, max, key| number(value, min, max, &format!("{path}.{key}"));
        number_at(cell.diameter_um, 0.01, width, "diameter_um")?;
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
        if let Some(rule) = &cell.oxygen {
            require("oxygen_response", &path)?;
            number_at(
                rule.consume_um_per_min,
                0.0,
                f64::MAX,
                "oxygen.consume_um_per_min",
            )?;
            ensure!(
                (rule.consume_um_per_min * dt).is_finite(),
                "{path}.oxygen.consume_um_per_min: consumption per step must be finite"
            );
            number_at(rule.arrest_below_um, 0.0, 1e15, "oxygen.arrest_below_um")?;
            if let Some(threshold) = rule.die_below_um {
                require("death", &path)?;
                number_at(threshold, 0.0, rule.arrest_below_um, "oxygen.die_below_um")?;
            }
        }
        if let Some(rule) = &cell.interaction {
            require("local_interactions", &path)?;
            require("death", &path)?;
            number_at(rule.radius_um, 0.01, width, "interaction.radius_um")?;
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
        "cells.yaml.populations: expected at least one population"
    );
    for (index, population) in cells.populations.iter().enumerate() {
        let path = format!("cells.yaml.populations[{index}]");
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
        number(
            population.radius_um,
            0.0,
            width / 2.0,
            &format!("{path}.radius_um"),
        )?;
        ensure!(
            population.center_um.iter().all(|coordinate| {
                coordinate - population.radius_um >= f64::from(min)
                    && coordinate + population.radius_um <= f64::from(max)
            }),
            "{path}.center_um: the seeded sphere must fit inside bounds_um"
        );
    }
    Ok(ValidatedModel(model))
}

fn number(value: f64, min: f64, max: f64, path: &str) -> Result<()> {
    ensure!(
        value.is_finite() && (min..=max).contains(&value),
        "{path}: expected a finite value between {min} and {max}"
    );
    Ok(())
}

// Restrict IDs before they reach generated literals, filenames, and CSV headers.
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

fn unique<'a>(ids: &mut HashSet<&'a str>, value: &'a str, path: &str) -> Result<()> {
    identifier(value, path)?;
    ensure!(ids.insert(value), "{path}: duplicate ID {value}");
    Ok(())
}
