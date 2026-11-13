//! Resolves a validated biological model and samples the simulation for output.

use crate::{
    Record,
    results::{self, Cell, Frame},
    vtk::{Series, write_cells, write_field},
};
use anyhow::{Context, Result, ensure};
use somasim_core::{
    FieldBoundary, FieldRule, InteractionRule, Population, PopulationId, ScalarField,
    SphericalMechanics, World,
};
use somasim_model::FieldBoundaryPolicy;
use somasim_validator::ValidatedModel;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
};

/// Execute the validated model for the condition recorded by the supervisor. Build the engine
/// from resolved rules and sample step zero, interval steps, and the final step so JSON, CSV,
/// and VTK exports refer to the same world states. The caller supplies the cancellation check
/// and records the terminal outcome.
pub(crate) fn run(
    root: &Path,
    record: &Record,
    model: &ValidatedModel,
    cancelled: impl Fn() -> bool,
) -> Result<()> {
    let condition_index = model
        .experiment
        .conditions
        .iter()
        .position(|condition| condition.id == record.condition)
        .context("saved model does not contain the recorded condition")?;
    let dt = model.experiment.time_step_min;
    let populations = model
        .cells
        .populations
        .iter()
        .map(|population| {
            let (type_index, cell) = model
                .cells
                .types
                .iter()
                .enumerate()
                .find(|(_, cell)| cell.id == population.cell_type)
                .expect("validated cell type reference");
            Population {
                count: population.count,
                center_um: population.center_um,
                radius_um: population.radius_um,
                diameter_um: cell.diameter_um,
                growth_um3_per_step: cell.growth_um3_per_min * dt,
                divide_at_um: cell.divide_at_um,
                movement_um: cell.movement_um,
                interaction: cell.interaction.as_ref().map(|rule| InteractionRule {
                    radius_um: rule.radius_um,
                    kill_probability: rule.kill_probability,
                    target_populations: model
                        .cells
                        .populations
                        .iter()
                        .enumerate()
                        .filter_map(|(index, candidate)| {
                            (candidate.cell_type == rule.target_type)
                                .then_some(PopulationId::from_index(index))
                        })
                        .collect(),
                }),
                field_rules: model
                    .field_rules(type_index)
                    .iter()
                    .map(|rule| FieldRule {
                        field_index: rule.field_index,
                        consume_um_per_step: rule.consume_per_step,
                        secrete_um_per_step: rule.secrete_per_step,
                        arrest_below_um: rule.arrest_below,
                        die_below_um: rule.die_below,
                    })
                    .collect(),
            }
        })
        .collect::<Vec<_>>();
    let bounds = model.environment.bounds_um.map(f64::from);
    let declarations = model.fields();
    let supplies = model.field_supplies(condition_index);
    let legacy = model.environment.field.is_some();
    let fields = declarations
        .iter()
        .zip(supplies)
        .enumerate()
        .map(|(index, (field, supply))| {
            let resolution = field.resolution as usize;
            let spacing = (bounds[1] - bounds[0]) / (resolution - 1) as f64;
            let active = !legacy
                || supply.concentrations[0] != supply.concentrations[1]
                || field.diffusion_um2_per_min > 0.0
                || field.decay_per_min > 0.0
                || populations
                    .iter()
                    .any(|p| p.field_rules.iter().any(|rule| rule.field_index == index));
            active
                .then(|| {
                    // Resolve the declaration policy with the selected condition's supply.
                    let [initial, fixed_face] = supply.concentrations;
                    let boundary = match field.boundary_policy {
                        FieldBoundaryPolicy::FixedConcentration => {
                            FieldBoundary::FixedConcentration(fixed_face)
                        }
                        FieldBoundaryPolicy::ZeroFlux => FieldBoundary::ZeroFlux,
                    };
                    let mut grid = ScalarField::with_boundary(
                        bounds,
                        resolution,
                        initial,
                        boundary,
                        field.diffusion_um2_per_min * dt / spacing.powi(2),
                        field.decay_per_min * dt,
                    )?;
                    for entry in &supply.regions {
                        let region = &model.environment.regions[entry.region_index];
                        grid.configure_region(
                            |position| region.contains_point(position),
                            entry.initial_um,
                            entry.source_um_per_step,
                        );
                    }
                    Ok(grid)
                })
                .transpose()
        })
        .collect::<Result<Vec<_>>>()?;
    let mut world = World::new(bounds, model.experiment.seed, &populations, fields)?;
    // Select the force phase only when the archived experiment requests it.
    if let Some(settings) = &record.spherical_mechanics {
        // Use the same physical time step as the rest of the resolved experiment.
        world = world.with_spherical_mechanics(SphericalMechanics {
            time_step_min: dt,
            adherence: settings.adherence,
            max_displacement_um: settings.max_displacement_um,
            interaction_margin_um: settings.coefficients.interaction_margin_um,
            repulsion: settings.coefficients.repulsion,
            attraction: settings.coefficients.attraction,
        });
    }
    let mut output = results::Writer::new(root, record, if legacy { &[] } else { declarations })?;
    let directory = root.join("vtk");
    fs::create_dir(&directory)?;
    let mut series = Series::create(&directory.join("cells.pvd"))?;
    let mut field_series = declarations
        .iter()
        .zip(world.fields())
        .map(|(field, grid)| {
            let stem = if legacy {
                "oxygen".into()
            } else {
                format!("field-{}", field.name)
            };
            let series = grid
                .as_ref()
                .map(|_| Series::create(&directory.join(format!("{stem}.pvd"))))
                .transpose()?;
            Ok((stem, series))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut log = OpenOptions::new().append(true).open(root.join("run.log"))?;
    writeln!(log, "Running {} with one thread", somasim_core::VERSION)?;
    let steps = model.experiment.steps;
    for scheduled_step in 0..=steps {
        ensure!(!cancelled(), "run cancelled");
        // Step zero exports the initialized world. Later frames use completed transitions.
        if scheduled_step > 0 {
            world
                .step()
                .with_context(|| format!("advancing Rust engine at step {scheduled_step}"))?;
        }
        let step = world.step_index();
        // Always export the terminal state, even when it falls between sample intervals.
        if step % model.experiment.snapshot_interval != 0 && step != steps {
            continue;
        }
        let ranges = world.fields().iter().zip(supplies).map(|(grid, supply)| {
            grid.as_ref()
                .map_or(supply.concentrations, ScalarField::range_um)
        });
        let frame = Frame {
            step,
            time_min: f64::from(step) * dt,
            field_range_um: if legacy { ranges.clone().next() } else { None },
            field_ranges_um: if legacy {
                Default::default()
            } else {
                declarations
                    .iter()
                    .map(|field| field.name.clone())
                    .zip(ranges)
                    .collect()
            },
            cells: world
                .cells()
                .iter()
                .map(|cell| Cell {
                    id: Some(cell.id),
                    position_um: cell.position_um,
                    diameter_um: cell.diameter_um(),
                    population: cell.population.index(),
                    arrested: cell.arrested,
                })
                .collect(),
        };
        output.frame(&frame)?;
        let name = format!("cells-{step}.vtp");
        write_cells(&directory.join(&name), &frame)?;
        series.frame(frame.time_min, &name)?;
        for ((field, grid), (stem, series)) in declarations
            .iter()
            .zip(world.fields())
            .zip(&mut field_series)
        {
            if let (Some(grid), Some(series)) = (grid, series) {
                let name = format!("{stem}-{step}.vti");
                let scalar = if legacy {
                    "oxygen_um".into()
                } else {
                    format!("{}_um", field.name)
                };
                write_field(&directory.join(&name), grid, &scalar)?;
                series.frame(frame.time_min, &name)?;
            }
        }
        writeln!(log, "SomaSim step {step}/{steps}")?;
    }
    series.finish()?;
    for (_, series) in field_series {
        if let Some(series) = series {
            series.finish()?;
        }
    }
    output.finish()
}
