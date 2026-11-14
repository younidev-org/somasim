//! Writes viewer JSON and population CSV from sampled simulation frames.

use crate::Record;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{BufWriter, Write},
    path::Path,
};

/// Version of the emitted JSON, CSV, and VTK result contract.
pub(crate) const SCHEMA_VERSION: u32 = 1;

/// A renderable cell in micrometers with a population index and arrest flag.
#[derive(Debug, Deserialize, Serialize)]
pub struct Cell {
    /// Stable across frames. Archived frames can omit this field.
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field_range_um: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub field_ranges_um: BTreeMap<String, [f64; 2]>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field_range_um: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub field_ranges_um: BTreeMap<String, [f64; 2]>,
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
    fields: Vec<String>,
}

impl Writer {
    /// Initialize the results directory and CSV schema before sampling the world. The recorded
    /// population and field declaration orders determine column order, which stays fixed
    /// throughout the run.
    pub(crate) fn new(
        root: &Path,
        record: &Record,
        fields: &[somasim_model::Field],
    ) -> Result<Self> {
        let path = root.join("results");
        fs::create_dir(&path)?;
        let mut metrics = BufWriter::new(File::create(path.join("counts.csv"))?);
        write!(metrics, "step,time_min,total")?;
        // Legacy runs retain their original CSV header for archived readers.
        if fields.is_empty() {
            write!(metrics, ",field_min_um,field_max_um")?;
        }
        for name in &record.populations {
            write!(metrics, ",count_{name},arrested_{name}")?;
        }
        for field in fields {
            write!(metrics, ",min_{}_um,max_{}_um", field.name, field.name)?;
        }
        writeln!(metrics)?;
        Ok(Self {
            path,
            metrics,
            fields: fields.iter().map(|field| field.name.clone()).collect(),
            results: Results {
                populations: record.populations.clone(),
                snapshots: Vec::new(),
            },
        })
    }

    /// Write one completed frame and its population summary. Call in increasing sampled-step
    /// order with the declared field ranges, so playback and CSV counts describe the same cell
    /// state and time.
    pub(crate) fn frame(&mut self, frame: &Frame) -> Result<()> {
        let step = frame.step;
        for &[min, max] in frame
            .field_range_um
            .iter()
            .chain(frame.field_ranges_um.values())
        {
            ensure!(
                min >= 0.0 && max >= min && max.is_finite(),
                "invalid field concentration range at step {step}"
            );
        }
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
        write!(self.metrics, "{step},{},{total}", frame.time_min)?;
        if let Some([min, max]) = frame.field_range_um {
            write!(self.metrics, ",{min},{max}")?;
        }
        for (count, arrested) in counts.iter().zip(&arrested) {
            write!(self.metrics, ",{count},{arrested}")?;
        }
        for name in &self.fields {
            let [min, max] = frame.field_ranges_um[name];
            write!(self.metrics, ",{min},{max}")?;
        }
        writeln!(self.metrics)?;
        let mut snapshot = BufWriter::new(File::create(self.path.join(format!("{step}.json")))?);
        serde_json::to_writer(&mut snapshot, frame)?;
        snapshot.flush()?;
        // Advertise a step only after its frame data has been flushed.
        self.results.snapshots.push(Snapshot {
            step,
            time_min: frame.time_min,
            total,
            counts,
            arrested,
            field_range_um: frame.field_range_um,
            field_ranges_um: frame.field_ranges_um.clone(),
        });
        Ok(())
    }

    /// Flush the metrics and write the final timeline index. Invoke after all frames have been
    /// written so a successful run advertises only complete snapshots.
    pub(crate) fn finish(mut self) -> Result<()> {
        self.metrics.flush()?;
        let mut index = BufWriter::new(File::create(self.path.join("index.json"))?);
        serde_json::to_writer(&mut index, &self.results)?;
        index.flush()?;
        Ok(())
    }
}
