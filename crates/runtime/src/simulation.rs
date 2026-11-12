//! Resolves a validated biological model and samples the simulation for output.

use crate::{
    Record,
    results::{self, Cell, Frame},
    vtk::{Series, write_cells, write_oxygen},
};
use anyhow::{Context, Result, ensure};
use somasim_core::{Colony, InteractionRule, OxygenGrid, OxygenRule, Population};
use somasim_validator::ValidatedModel;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
};

pub(crate) fn run(
    root: &Path,
    record: &Record,
    model: &ValidatedModel,
    cancelled: impl Fn() -> bool,
) -> Result<()> {
    let condition = model
        .experiment
        .conditions
        .iter()
        .find(|condition| condition.id == record.condition)
        .context("saved model does not contain the recorded condition")?;
    let dt = model.experiment.time_step_min;
    let populations = model
        .cells
        .populations
        .iter()
        .map(|population| {
            let cell = model
                .cells
                .types
                .iter()
                .find(|cell| cell.id == population.cell_type)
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
                            (candidate.cell_type == rule.target_type).then_some(index)
                        })
                        .collect(),
                }),
                oxygen: cell.oxygen.as_ref().map(|rule| OxygenRule {
                    consume_um_per_step: rule.consume_um_per_min * dt,
                    arrest_below_um: rule.arrest_below_um,
                    die_below_um: rule.die_below_um,
                }),
            }
        })
        .collect::<Vec<_>>();
    let bounds = model.environment.bounds_um.map(f64::from);
    let field = &model.environment.field;
    let resolution = field.resolution as usize;
    let spacing = (bounds[1] - bounds[0]) / (resolution - 1) as f64;
    let concentrations = [condition.initial_oxygen_um, condition.boundary_oxygen_um];
    let active_field = concentrations[0] != concentrations[1]
        || field.diffusion_um2_per_min > 0.0
        || field.decay_per_min > 0.0
        || populations
            .iter()
            .any(|population| population.oxygen.is_some());
    let mut oxygen = active_field
        .then(|| {
            OxygenGrid::new(
                bounds,
                resolution,
                concentrations,
                field.diffusion_um2_per_min * dt / spacing.powi(2),
                field.decay_per_min * dt,
            )
        })
        .transpose()?;
    let mut colony = Colony::new(bounds, model.experiment.seed, &populations)?;
    let mut output = results::Writer::new(root, record)?;
    let directory = root.join("vtk");
    fs::create_dir(&directory)?;
    let mut series = Series::create(&directory.join("cells.pvd"))?;
    let mut oxygen_series = active_field
        .then(|| Series::create(&directory.join("oxygen.pvd")))
        .transpose()?;
    let mut log = OpenOptions::new().append(true).open(root.join("run.log"))?;
    writeln!(log, "Running {} with one thread", somasim_core::VERSION)?;
    let steps = model.experiment.steps;
    for step in 0..=steps {
        ensure!(!cancelled(), "run cancelled");
        if step > 0 {
            colony
                .step(oxygen.as_mut())
                .with_context(|| format!("advancing Rust engine at step {step}"))?;
        }
        if step % model.experiment.snapshot_interval != 0 && step != steps {
            continue;
        }
        let frame = Frame {
            step,
            time_min: f64::from(step) * dt,
            field_range_um: oxygen.as_ref().map_or(concentrations, OxygenGrid::range_um),
            cells: colony
                .cells()
                .iter()
                .map(|cell| Cell {
                    id: Some(cell.id),
                    position_um: cell.position_um,
                    diameter_um: cell.diameter_um(),
                    population: cell.population,
                    arrested: cell.arrested,
                })
                .collect(),
        };
        output.frame(&frame)?;
        let name = format!("cells-{step}.vtp");
        write_cells(&directory.join(&name), &frame)?;
        series.frame(frame.time_min, &name)?;
        if let (Some(grid), Some(series)) = (&oxygen, &mut oxygen_series) {
            let name = format!("oxygen-{step}.vti");
            write_oxygen(&directory.join(&name), grid, bounds[0], spacing, resolution)?;
            series.frame(frame.time_min, &name)?;
        }
        writeln!(log, "SomaSim step {step}/{steps}")?;
    }
    series.finish()?;
    if let Some(series) = oxygen_series {
        series.finish()?;
    }
    output.finish()
}
