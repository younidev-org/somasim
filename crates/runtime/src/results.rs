//! Persist the viewer timeline and population CSV from completed frames. The timeline
//! carries the result schema version so playback can choose a format without consulting
//! the engine that generated it.

use crate::Record;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{BufWriter, Write},
    path::Path,
};

/// Version of the emitted JSON, CSV, and VTK result contract.
pub(crate) const SCHEMA_VERSION: u32 = 1;

/// Physical length unit for the viewer, VTK coordinates, and static region metadata.
pub(crate) const LENGTH_UNIT: &str = "µm";

/// Untagged indexes from older runs already have the version-one payload shape.
///
/// # Returns
/// The historical result schema version.
fn legacy_schema_version() -> u32 {
    // Tie compatibility to the historical version even when the writer changes.
    1
}

/// Read the version before attempting to decode fields a future index could change.
#[derive(Deserialize)]
struct IndexVersion {
    /// Omission is the original viewer format. Explicit values must be supported.
    #[serde(default = "legacy_schema_version")]
    schema_version: u32,
}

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
    /// Authored type, containment, and state records for all live agents.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agents: Vec<crate::authored::AgentDetails>,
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
    /// Values in the index's declaration order. A null represents an empty scope.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub measurements: Vec<Option<f64>>,
}

/// Stable label and display unit for one authored result column.
#[derive(Debug, Deserialize, Serialize)]
pub struct MeasurementSeries {
    pub label: String,
    pub unit: String,
}

/// Snapshot order and population names shared by the CLI and desktop.
#[derive(Debug, Deserialize, Serialize)]
pub struct Results {
    /// Version of this index and its associated frames and exports.
    #[serde(default = "legacy_schema_version")]
    pub schema_version: u32,
    pub populations: Vec<String>,
    pub snapshots: Vec<Snapshot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub measurements: Vec<MeasurementSeries>,
}

impl Results {
    /// Reopen a finalized index after identifying its result format. Keep both passes
    /// on the same bytes so a changed file cannot mix version and payload.
    ///
    /// # Parameters
    /// - `path`: Saved viewer index in a completed run.
    ///
    /// # Returns
    /// The ordered playback timeline and population labels.
    ///
    /// # Errors
    /// Returns an error if the index is unavailable, malformed, or uses an unsupported format.
    pub(crate) fn read(path: &Path) -> Result<Self> {
        // Load one snapshot of the index for both version detection and decoding.
        let bytes = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        // Only the version marker is decoded in this pass.
        let version: IndexVersion =
            serde_json::from_slice(&bytes).context("reading result schema version")?;
        // Diagnose incompatible schemas before checking payload fields.
        ensure!(
            version.schema_version == SCHEMA_VERSION,
            "unsupported result schema version {} (expected {SCHEMA_VERSION})",
            version.schema_version
        );
        // Version one can deserialize both tagged and historical untagged indexes.
        let results: Self = serde_json::from_slice(&bytes)
            .with_context(|| format!("reading {}", path.display()))?;
        ensure!(
            results
                .snapshots
                .iter()
                .all(
                    |sample| sample.measurements.len() == results.measurements.len()
                        && sample
                            .measurements
                            .iter()
                            .flatten()
                            .all(|value| value.is_finite())
                ),
            "inconsistent measurement series in result index"
        );
        Ok(results)
    }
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
        measurements: Vec<MeasurementSeries>,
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
                // Stamp the exported contract independently of the engine and run record.
                schema_version: SCHEMA_VERSION,
                populations: record.populations.clone(),
                snapshots: Vec::new(),
                measurements,
            },
        })
    }

    /// Write one completed frame and its population summary. Call in increasing sampled-step
    /// order with the declared field ranges, so playback and CSV counts describe the same cell
    /// state and time.
    pub(crate) fn frame(&mut self, frame: &Frame, measurements: Vec<Option<f64>>) -> Result<()> {
        let step = frame.step;
        ensure!(
            measurements.len() == self.results.measurements.len()
                && measurements.iter().flatten().all(|value| value.is_finite()),
            "invalid measurements at step {step}"
        );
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
            measurements,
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
