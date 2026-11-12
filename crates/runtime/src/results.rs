//! Indexes decoded native VTK frames and writes viewer JSON and population CSV.

use crate::Record;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{BufRead, BufWriter, Write},
    path::Path,
};

/// A renderable cell in micrometers with a population index and arrest flag.
#[derive(Debug, Deserialize, Serialize)]
pub struct Cell {
    pub position_um: [f64; 3],
    pub diameter_um: f64,
    pub population: usize,
    pub arrested: bool,
}

/// One snapshot with physical simulation time and field concentration range.
#[derive(Debug, Deserialize, Serialize)]
pub struct Frame {
    pub step: u32,
    pub time_min: f64,
    pub field_range_um: [f64; 2],
    pub cells: Vec<Cell>,
}

/// Counts and field summary for one frame.
#[derive(Debug, Deserialize, Serialize)]
pub struct Snapshot {
    pub step: u32,
    pub time_min: f64,
    pub total: usize,
    pub counts: Vec<usize>,
    pub arrested: Vec<usize>,
    pub field_range_um: [f64; 2],
}

/// Snapshot order and population names shared by the CLI and desktop.
#[derive(Debug, Deserialize, Serialize)]
pub struct Results {
    pub populations: Vec<String>,
    pub snapshots: Vec<Snapshot>,
}

#[derive(Deserialize)]
struct Decoded {
    step: u32,
    field_range_um: [f64; 2],
    cells: Vec<([f64; 3], f64, usize, bool)>,
}

pub(crate) fn convert(
    root: &Path,
    record: &Record,
    input: impl BufRead,
    cancelled: impl Fn() -> bool,
) -> Result<()> {
    let path = root.join("results");
    fs::create_dir(&path)?;
    let mut metrics = BufWriter::new(File::create(path.join("counts.csv"))?);
    write!(metrics, "step,time_min,total,field_min_um,field_max_um")?;
    for name in &record.populations {
        write!(metrics, ",count_{name},arrested_{name}")?;
    }
    writeln!(metrics)?;
    let mut results = Results {
        populations: record.populations.clone(),
        snapshots: Vec::new(),
    };
    let mut lines = input.lines();
    let expected = (0..record.steps)
        .step_by(record.snapshot_interval as usize)
        .chain(std::iter::once(record.steps));
    for step in expected {
        ensure!(!cancelled(), "run cancelled");
        let line = lines
            .next()
            .with_context(|| format!("missing VTK frame at step {step}"))??;
        let raw: Decoded =
            serde_json::from_str(&line).with_context(|| format!("decoding VTK step {step}"))?;
        ensure!(
            raw.step == step,
            "expected VTK step {step}, found {}",
            raw.step
        );
        ensure!(
            raw.field_range_um[0] >= 0.0 && raw.field_range_um[1] >= raw.field_range_um[0],
            "invalid field concentration range at step {step}"
        );
        let mut frame = Frame {
            step,
            time_min: f64::from(step) * record.time_step_min,
            field_range_um: raw.field_range_um,
            cells: Vec::with_capacity(raw.cells.len()),
        };
        let mut counts = vec![0; results.populations.len()];
        let mut arrested_counts = counts.clone();
        for (position_um, diameter_um, population, arrested) in raw.cells {
            ensure!(
                population < counts.len() && diameter_um > 0.0,
                "invalid cell at step {step}"
            );
            counts[population] += 1;
            arrested_counts[population] += usize::from(arrested);
            frame.cells.push(Cell {
                position_um,
                diameter_um,
                population,
                arrested,
            });
        }
        let [min, max] = frame.field_range_um;
        let total = frame.cells.len();
        write!(metrics, "{step},{},{total},{min},{max}", frame.time_min)?;
        for (count, arrested) in counts.iter().zip(&arrested_counts) {
            write!(metrics, ",{count},{arrested}")?;
        }
        writeln!(metrics)?;
        let mut snapshot = BufWriter::new(File::create(path.join(format!("{step}.json")))?);
        serde_json::to_writer(&mut snapshot, &frame)?;
        snapshot.flush()?;
        results.snapshots.push(Snapshot {
            step,
            time_min: frame.time_min,
            total,
            counts,
            arrested: arrested_counts,
            field_range_um: frame.field_range_um,
        });
    }
    ensure!(lines.next().is_none(), "unexpected extra VTK frames");
    metrics.flush()?;
    let mut index = BufWriter::new(File::create(path.join("index.json"))?);
    serde_json::to_writer(&mut index, &results)?;
    index.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Engine, Run};
    use somasim_model::Sources;
    use std::io::Cursor;

    fn record(root: &Path) -> Record {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/tumor-spheroid");
        let mut sources = Sources::read(&dir).unwrap();
        sources.experiment = sources.experiment.replace("steps: 30", "steps: 7");
        Run::prepare(&root.join("run"), &sources, "normal", Engine::Native)
            .unwrap()
            .record()
            .unwrap()
    }

    #[test]
    fn indexes_cells_by_population_and_preserves_the_final_step() {
        let root = tempfile::tempdir().unwrap();
        let record = record(root.path());
        let input =
            br#"{"step":0,"field_range_um":[8,40],"cells":[[[0,1,2],8,0,true],[[3,4,5],7,1,false]]}
{"step":5,"field_range_um":[7,40],"cells":[]}
{"step":7,"field_range_um":[6,40],"cells":[]}
"#;
        convert(root.path(), &record, Cursor::new(input), || false).unwrap();
        let data: Results = crate::read_json(&root.path().join("results/index.json")).unwrap();
        assert_eq!(
            data.snapshots
                .iter()
                .map(|frame| frame.step)
                .collect::<Vec<_>>(),
            [0, 5, 7]
        );
        assert_eq!(data.snapshots[0].counts, [1, 1]);
        assert_eq!(data.snapshots[0].arrested, [1, 0]);
        assert_eq!(data.snapshots[2].time_min, 7.0);
        let frame: Frame = crate::read_json(&root.path().join("results/0.json")).unwrap();
        assert_eq!(frame.cells[0].position_um, [0.0, 1.0, 2.0]);
    }

    #[test]
    fn rejects_a_missing_native_snapshot() {
        let root = tempfile::tempdir().unwrap();
        let record = record(root.path());
        let input = br#"{"step":0,"field_range_um":[8,40],"cells":[]}"#;
        let error = convert(root.path(), &record, Cursor::new(input), || false).unwrap_err();
        assert!(error.to_string().contains("missing VTK frame at step 5"));
    }
}
