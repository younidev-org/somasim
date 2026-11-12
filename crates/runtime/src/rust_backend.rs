//! Resolves the R1 YAML subset and exports Rust engine frames without a VTK runtime.

use crate::{
    Record,
    results::{self, Cell, Frame},
};
use anyhow::{Context, Result, ensure};
use somasim_core::{Colony, MAX_CELLS, Population};
use somasim_validator::ValidatedModel;
use std::{
    fs::{self, File, OpenOptions},
    io::{BufWriter, Write},
    path::Path,
};

/// Reject rules the Rust kernel cannot execute before reserving a run directory.
pub fn validate_rust(model: &ValidatedModel) -> Result<()> {
    let field = &model.environment.field;
    ensure!(
        field.diffusion_um2_per_min == 0.0
            && field.decay_per_min == 0.0
            && model
                .experiment
                .conditions
                .iter()
                .all(|c| c.initial_oxygen_um == c.boundary_oxygen_um),
        "Rust backend requires a uniform, inert field with zero diffusion and decay"
    );
    ensure!(
        model.experiment.threads == 1,
        "Rust backend requires experiment.yaml.threads: 1"
    );
    for cell in &model.cells.types {
        ensure!(
            cell.movement_um == 0.0 && cell.oxygen.is_none() && cell.interaction.is_none(),
            "Rust backend does not support movement, oxygen response, or local interactions (cell type {})",
            cell.id
        );
    }
    for capability in &model.experiment.capabilities {
        ensure!(
            matches!(
                capability.as_str(),
                "mechanics" | "growth" | "division" | "diffusion"
            ),
            "Rust backend does not support capability {capability}"
        );
    }
    let count: u64 = model
        .cells
        .populations
        .iter()
        .map(|population| u64::from(population.count))
        .sum();
    ensure!(
        count <= MAX_CELLS as u64,
        "Rust backend supports at most {MAX_CELLS} live cells"
    );
    Ok(())
}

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
            }
        })
        .collect::<Vec<_>>();
    let mut colony = Colony::new(
        model.environment.bounds_um.map(f64::from),
        model.experiment.seed,
        &populations,
    )?;
    let mut output = results::Writer::new(root, record)?;
    let directory = root.join("vtk");
    fs::create_dir(&directory)?;
    let mut series = BufWriter::new(File::create(directory.join("cells.pvd"))?);
    writeln!(
        series,
        r#"<?xml version="1.0"?>
<VTKFile type="Collection" version="0.1" byte_order="LittleEndian">
  <Collection>"#
    )?;
    let mut log = OpenOptions::new().append(true).open(root.join("run.log"))?;
    writeln!(log, "Running {} with one thread", somasim_core::VERSION)?;
    let steps = model.experiment.steps;
    for step in 0..=steps {
        ensure!(!cancelled(), "run cancelled");
        if step > 0 {
            colony
                .step()
                .with_context(|| format!("advancing Rust engine at step {step}"))?;
        }
        if step % model.experiment.snapshot_interval != 0 && step != steps {
            continue;
        }
        let frame = Frame {
            step,
            time_min: f64::from(step) * dt,
            field_range_um: [condition.initial_oxygen_um; 2],
            cells: colony
                .cells()
                .iter()
                .map(|cell| Cell {
                    id: Some(cell.id),
                    position_um: cell.position_um,
                    diameter_um: cell.diameter_um(),
                    population: cell.population,
                    arrested: false,
                })
                .collect(),
        };
        output.frame(&frame)?;
        let name = format!("cells-{step}.vtp");
        write_vtp(&directory.join(&name), &frame)?;
        writeln!(
            series,
            r#"    <DataSet timestep="{}" group="" part="0" file="{name}"/>"#,
            frame.time_min
        )?;
        writeln!(log, "SomaSim step {step}/{steps}")?;
    }
    writeln!(series, "  </Collection>\n</VTKFile>")?;
    series.flush()?;
    output.finish()
}

fn write_vtp(path: &Path, frame: &Frame) -> Result<()> {
    let count = frame.cells.len();
    let mut file = BufWriter::new(File::create(path)?);
    writeln!(
        file,
        r#"<?xml version="1.0"?>
<VTKFile type="PolyData" version="0.1" byte_order="LittleEndian">
  <PolyData>
    <FieldData><DataArray type="Float64" Name="TimeValue" NumberOfTuples="1" format="ascii">{}</DataArray></FieldData>
    <Piece NumberOfPoints="{count}" NumberOfVerts="{count}" NumberOfLines="0" NumberOfStrips="0" NumberOfPolys="0">
      <PointData GlobalIds="cell_id">"#,
        frame.time_min
    )?;
    array(
        &mut file,
        "Int64",
        "cell_id",
        frame
            .cells
            .iter()
            .map(|cell| cell.id.expect("Rust cell ID")),
    )?;
    array(
        &mut file,
        "Float64",
        "diameter_um",
        frame.cells.iter().map(|cell| cell.diameter_um),
    )?;
    array(
        &mut file,
        "UInt32",
        "population",
        frame.cells.iter().map(|cell| cell.population),
    )?;
    array(
        &mut file,
        "UInt8",
        "arrested",
        frame.cells.iter().map(|cell| u8::from(cell.arrested)),
    )?;
    writeln!(
        file,
        r#"      </PointData>
      <Points><DataArray type="Float64" Name="position_um" NumberOfComponents="3" format="ascii">"#
    )?;
    for cell in &frame.cells {
        let [x, y, z] = cell.position_um;
        writeln!(file, "{x} {y} {z}")?;
    }
    writeln!(file, "      </DataArray></Points>\n      <Verts>")?;
    array(&mut file, "Int32", "connectivity", 0..count)?;
    array(&mut file, "Int32", "offsets", 1..=count)?;
    writeln!(
        file,
        "      </Verts>\n    </Piece>\n  </PolyData>\n</VTKFile>"
    )?;
    file.flush()?;
    Ok(())
}

fn array(
    file: &mut impl Write,
    kind: &str,
    name: &str,
    values: impl Iterator<Item = impl std::fmt::Display>,
) -> Result<()> {
    writeln!(
        file,
        r#"<DataArray type="{kind}" Name="{name}" format="ascii">"#
    )?;
    for value in values {
        writeln!(file, "{value}")?;
    }
    writeln!(file, "</DataArray>")?;
    Ok(())
}
