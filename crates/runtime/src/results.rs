//! Writes viewer JSON and population CSV from sampled simulation frames.

use crate::Record;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{BufWriter, Write},
    path::Path,
};

/// A renderable cell in micrometers with a population index and arrest flag.
#[derive(Debug, Deserialize, Serialize)]
pub struct Cell {
    /// Stable across frames. Archived V1 frames can omit this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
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

/// Writes the viewer and CSV files for a run.
pub(crate) struct Writer {
    path: std::path::PathBuf,
    metrics: BufWriter<File>,
    results: Results,
}

impl Writer {
    pub(crate) fn new(root: &Path, record: &Record) -> Result<Self> {
        let path = root.join("results");
        fs::create_dir(&path)?;
        let mut metrics = BufWriter::new(File::create(path.join("counts.csv"))?);
        write!(metrics, "step,time_min,total,field_min_um,field_max_um")?;
        for name in &record.populations {
            write!(metrics, ",count_{name},arrested_{name}")?;
        }
        writeln!(metrics)?;
        Ok(Self {
            path,
            metrics,
            results: Results {
                populations: record.populations.clone(),
                snapshots: Vec::new(),
            },
        })
    }

    pub(crate) fn frame(&mut self, frame: &Frame) -> Result<()> {
        let step = frame.step;
        let [min, max] = frame.field_range_um;
        ensure!(
            min >= 0.0 && max >= min,
            "invalid field concentration range at step {step}"
        );
        let mut counts = vec![0; self.results.populations.len()];
        let mut arrested = counts.clone();
        for cell in &frame.cells {
            ensure!(
                cell.population < counts.len() && cell.diameter_um > 0.0,
                "invalid cell at step {step}"
            );
            counts[cell.population] += 1;
            arrested[cell.population] += usize::from(cell.arrested);
        }
        let total = frame.cells.len();
        write!(
            self.metrics,
            "{step},{},{total},{min},{max}",
            frame.time_min
        )?;
        for (count, arrested) in counts.iter().zip(&arrested) {
            write!(self.metrics, ",{count},{arrested}")?;
        }
        writeln!(self.metrics)?;
        let mut snapshot = BufWriter::new(File::create(self.path.join(format!("{step}.json")))?);
        serde_json::to_writer(&mut snapshot, frame)?;
        snapshot.flush()?;
        self.results.snapshots.push(Snapshot {
            step,
            time_min: frame.time_min,
            total,
            counts,
            arrested,
            field_range_um: frame.field_range_um,
        });
        Ok(())
    }

    pub(crate) fn finish(mut self) -> Result<()> {
        self.metrics.flush()?;
        let mut index = BufWriter::new(File::create(self.path.join("index.json"))?);
        serde_json::to_writer(&mut index, &self.results)?;
        index.flush()?;
        Ok(())
    }
}
