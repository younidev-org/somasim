//! Record the effective inputs used to initialize a simulation.

use crate::{Execution, Record, results};
use anyhow::Result;
use serde_json::{Value, json};
use somasim_core::{Population, World};
use somasim_model::FieldBoundaryPolicy;
use somasim_validator::ValidatedModel;
use std::{io::Write, path::Path};

/// Write the versioned resolved configuration using the initialized world's solver settings.
///
/// # Parameters
/// - `root`: Prepared run directory.
/// - `record`: Run identity, seed, and recorded mechanics.
/// - `model`: Validated source used to construct the world.
/// - `execution`: Resolved CPU worker settings.
/// - `condition_index`: Selected experiment condition slot.
/// - `world`: Initialized world before its first step.
/// - `populations`: Resolved population rules from the same world initialization.
///
/// # Returns
/// Success once the complete document replaces the destination.
///
/// # Errors
/// Returns an error if serialization or atomic publication fails.
pub(crate) fn write_resolved(
    root: &Path,
    record: &Record,
    model: &ValidatedModel,
    execution: Execution,
    condition_index: usize,
    world: &World,
    populations: &[Population],
) -> Result<()> {
    let dt = model.experiment.time_step_min;
    let bounds = model.environment.bounds_um.map(f64::from);
    let mut configuration = json!({
        "schema_version": 1,
        "output_schema_version": results::SCHEMA_VERSION,
        "language_version": record.language_version,
        "engine_version": somasim_core::VERSION,
        "execution_mode": execution.mode,
        "requested_threads": execution.requested_threads,
        "automatic_threads": execution.automatic,
        "effective_threads": execution.effective_threads,
        "threads": record.threads,
        "condition": record.condition,
        "seed": record.seed,
        "steps": record.steps,
        "time_step_min": dt,
        "snapshot_interval": record.snapshot_interval,
        "units": {"length": results::LENGTH_UNIT, "time": "min", "volume": "µm³", "concentration": "µM"},
        "bounds_um": bounds,
        "mechanics": record.spherical_mechanics.as_ref().map_or_else(
            || json!({"solver": if record.snapshot_contacts {
                somasim_core::SNAPSHOT_CONTACT_VERSION
            } else {
                "positional_relaxation"
            }}),
            |settings| json!(settings),
        ),
        "regions": model.environment.regions,
        "populations": resolved_populations(model, populations),
        "fields": resolved_fields(model, condition_index, world, bounds[1] - bounds[0]),
    });

    if !model.rules.controls.is_empty() {
        configuration["controls"] = json!(model.controls(condition_index));
    }

    // Publish only after the complete document has been written in the run directory.
    let mut file = tempfile::NamedTempFile::new_in(root)?;
    serde_json::to_writer_pretty(&mut file, &configuration)?;
    writeln!(file)?;
    file.persist(root.join("resolved.json"))?;
    Ok(())
}

/// Record each authored population with its resolved initialization and native rules.
///
/// # Parameters
/// - `model`: Validated population declarations in source order.
/// - `populations`: Effective engine populations in the same slot order, followed by any
///   populations reserved for creation actions.
///
/// # Returns
/// The versioned population payload in declaration order.
fn resolved_populations(model: &ValidatedModel, populations: &[Population]) -> Vec<Value> {
    populations
        .iter()
        .zip(&model.cells.populations)
        .map(|(population, declaration)| {
            json!({
                "name": declaration.id,
                "cell_type": declaration.cell_type,
                "seed_region": declaration.region,
                "count": population.count,
                "center_um": population.center_um,
                "radius_um": population.radius_um,
                "diameter_um": population.diameter_um,
                "movement_um_per_step": population.movement_um,
                "growth_um3_per_step": population.growth_um3_per_step,
                "divide_at_um": population.divide_at_um,
                "division": population.division.map(|rule| json!({
                    "daughter_to_parent_ratio": rule.daughter_to_parent_ratio, "axis": rule.axis,
                })),
                "chemotaxis": population.chemotaxis.map(|rule| json!({
                    "field_index": rule.field_index, "movement_um_per_step": rule.movement_um,
                })),
                "interaction": population.interaction.as_ref().map(|rule| json!({
                    "target_population_indices": rule.target_populations.iter().map(|id| id.index()).collect::<Vec<_>>(),
                    "radius_um": rule.radius_um, "kill_probability_per_step": rule.kill_probability,
                })),
                "field_rules": population.field_rules.iter().map(|rule| json!({
                    "field_index": rule.field_index,
                    "consume_um_per_step": rule.consume_um_per_step,
                    "secrete_um_per_step": rule.secrete_um_per_step,
                    "arrest_below_um": rule.arrest_below_um,
                    "die_below_um": rule.die_below_um,
                })).collect::<Vec<_>>(),
            })
        })
        .collect()
}

/// Record transport in the units and discretization used by the solver.
///
/// # Parameters
/// - `model`: Validated fields and per-condition supplies in declaration order.
/// - `condition_index`: Selected experiment condition slot.
/// - `world`: Initialized field grids in the same declaration order.
/// - `domain_width_um`: Edge length of the cubic domain in micrometers.
///
/// # Returns
/// The versioned field payload, including disabled fields.
fn resolved_fields(
    model: &ValidatedModel,
    condition_index: usize,
    world: &World,
    domain_width_um: f64,
) -> Vec<Value> {
    let dt = model.experiment.time_step_min;
    model
        .fields()
        .iter()
        .zip(model.field_supplies(condition_index))
        .zip(world.fields())
        .map(|((field, supply), grid)| {
            let spacing = domain_width_um / f64::from(field.resolution - 1);
            json!({
                "name": field.name, "active": grid.is_some(), "resolution": field.resolution,
                "spacing_um": spacing,
                "diffusion_step": field.diffusion_um2_per_min * dt / spacing.powi(2),
                "decay_step": field.decay_per_min * dt,
                "initial_um": supply.concentrations[0],
                "boundary": match field.boundary_policy {
                    FieldBoundaryPolicy::FixedConcentration => json!({
                        "policy": "fixed_concentration", "concentration_um": supply.concentrations[1],
                    }),
                    FieldBoundaryPolicy::ZeroFlux => json!({"policy": "zero_flux"}),
                },
                "regional_supply": supply.regions.iter().map(|entry| json!({
                    "region_index": entry.region_index, "initial_um": entry.initial_um,
                    "source_um_per_step": entry.source_um_per_step,
                })).collect::<Vec<_>>(),
            })
        })
        .collect()
}
