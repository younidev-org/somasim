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
    /// Physical center in x, y, z order and µm.
    pub position_um: [f64; 3],
    /// Sphere diameter in µm, derived from the completed volume.
    pub diameter_um: f64,
    /// Slot in the run's ordered population labels.
    pub population: usize,
    /// Whether active movement, growth, and division are suspended.
    pub arrested: bool,
}

/// One snapshot with physical simulation time and field concentration range.
#[derive(Debug, Deserialize, Serialize)]
pub struct Frame {
    /// Completed transition index, including zero for initialized state.
    pub step: u32,
    /// Physical time at this step in minutes.
    pub time_min: f64,
    /// Single-field concentration range in µM for legacy archives.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field_range_um: Option<[f64; 2]>,
    /// Concentration ranges in µM keyed by declared field name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub field_ranges_um: BTreeMap<String, [f64; 2]>,
    /// Free cells in world traversal order, aligned with the VTK vertices.
    pub cells: Vec<Cell>,
    /// Authored type, containment, and state records for all live agents.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agents: Vec<crate::authored::AgentDetails>,
}

impl Frame {
    /// Count free cells in declaration order for both export and historical JSON playback.
    /// Reject cells that cannot be assigned to a displayed population.
    pub(super) fn population_counts(
        &self,
        population_count: usize,
    ) -> Result<(Vec<usize>, Vec<usize>)> {
        let step = self.step;
        let mut counts = vec![0; population_count];
        let mut arrested = counts.clone();
        for cell in &self.cells {
            ensure!(
                cell.population < counts.len()
                    && cell.diameter_um > 0.0
                    && cell.diameter_um.is_finite(),
                "invalid cell at step {step}"
            );
            counts[cell.population] += 1;
            arrested[cell.population] += usize::from(cell.arrested);
        }
        Ok((counts, arrested))
    }
}

/// Counts and field summary for one frame.
#[derive(Debug, Deserialize, Serialize)]
pub struct Snapshot {
    /// Completed transition index used to reopen the frame.
    pub step: u32,
    /// Physical time used by the timeline and the corresponding VTK collection.
    pub time_min: f64,
    /// Total number of free cells rendered in the frame.
    pub total: usize,
    /// Free-cell counts in population order.
    pub counts: Vec<usize>,
    /// Arrested free-cell counts in the same population order.
    pub arrested: Vec<usize>,
    /// Single-field concentration range in µM for legacy archives.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field_range_um: Option<[f64; 2]>,
    /// Named concentration ranges in µM for the completed grids.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub field_ranges_um: BTreeMap<String, [f64; 2]>,
    /// Values in the index's declaration order. A null represents an empty scope.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub measurements: Vec<Option<f64>>,
}

/// Stable label and display unit for one authored result column.
#[derive(Debug, Deserialize, Serialize)]
pub struct MeasurementSeries {
    /// Authored label shared with comparison views.
    pub label: String,
    /// Display unit carried alongside the sampled values.
    pub unit: String,
}

/// Snapshot order and population names shared by the CLI and desktop.
#[derive(Debug, Deserialize, Serialize)]
pub struct Results {
    /// Version of this index and its associated frames and exports.
    #[serde(default = "legacy_schema_version")]
    pub schema_version: u32,
    /// Population labels in the same order as every summary count array.
    pub populations: Vec<String>,
    /// Step-ordered timeline, including the initialized and final frames.
    pub snapshots: Vec<Snapshot>,
    /// Authored series in the same order as each sample's values.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub measurements: Vec<MeasurementSeries>,
}

/// Check legacy and named concentration ranges at both ends of the archive boundary.
fn validate_ranges<'a>(step: u32, ranges: impl Iterator<Item = &'a [f64; 2]>) -> Result<()> {
    for &[min, max] in ranges {
        ensure!(
            min >= 0.0 && max >= min && max.is_finite(),
            "invalid field concentration range at step {step}"
        );
    }
    Ok(())
}

impl Results {
    /// Look up a published step in the validated, strictly ordered timeline.
    pub(super) fn snapshot(&self, step: u32) -> Result<&Snapshot> {
        let index = self
            .snapshots
            .binary_search_by_key(&step, |entry| entry.step)
            .ok()
            .with_context(|| format!("unknown snapshot step {step}"))?;
        Ok(&self.snapshots[index])
    }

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
        ensure!(!results.snapshots.is_empty(), "empty result timeline");
        let mut previous: Option<&Snapshot> = None;
        for sample in &results.snapshots {
            let step = sample.step;
            ensure!(
                sample.time_min >= 0.0
                    && previous
                        .is_none_or(|last| { step > last.step && sample.time_min > last.time_min }),
                "invalid result timeline at step {step}"
            );
            previous = Some(sample);
            // Studio indexes both arrays by population slot. Check totals without overflow.
            ensure!(
                sample.counts.len() == results.populations.len()
                    && sample.arrested.len() == results.populations.len()
                    && sample
                        .counts
                        .iter()
                        .zip(&sample.arrested)
                        .all(|(total, arrested)| arrested <= total)
                    && sample
                        .counts
                        .iter()
                        .copied()
                        .try_fold(0usize, usize::checked_add)
                        == Some(sample.total),
                "inconsistent population counts at step {step}"
            );
            ensure!(
                sample.measurements.len() == results.measurements.len()
                    && sample
                        .measurements
                        .iter()
                        .flatten()
                        .all(|value| value.is_finite()),
                "inconsistent measurement series in result index at step {step}"
            );
            validate_ranges(
                step,
                sample
                    .field_range_um
                    .iter()
                    .chain(sample.field_ranges_um.values()),
            )?;
        }
        Ok(results)
    }
}

/// Writes the viewer and CSV files for a run.
pub(crate) struct Writer {
    /// Run-owned result directory containing the timeline and sampled frames.
    path: std::path::PathBuf,
    /// Population count stream in the fixed CSV column order.
    metrics: BufWriter<File>,
    /// Timeline under construction. Frames append only after their data is written.
    results: Results,
    /// Named fields in the order used by the CSV header.
    fields: Vec<String>,
}

impl Writer {
    /// Initialize the results directory and CSV schema before sampling the world. The recorded
    /// population and field declaration orders determine column order, which stays fixed
    /// throughout the run.
    ///
    /// # Parameters
    /// - `root`: Prepared run directory with no existing results folder.
    /// - `record`: Run metadata specifying declared population labels.
    /// - `fields`: Field declaration order, or empty for the historical single-field layout.
    /// - `measurements`: Ordered series labels and units for the viewer index.
    ///
    /// # Returns
    /// Writer ready to sample completed states at increasing steps.
    ///
    /// # Errors
    /// Reports a directory, file creation, or header write failure.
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
    ///
    /// # Parameters
    /// - `self`: Open writer using the run's fixed output schema.
    /// - `frame`: Completed world sample at its published step and time.
    /// - `measurements`: Values aligned with the declaration order.
    ///
    /// # Returns
    /// Success after writing the frame and adding its timeline entry.
    ///
    /// # Errors
    /// Reports invalid cell slots, measurement values, field ranges, or write failures.
    pub(crate) fn frame(&mut self, frame: &Frame, measurements: Vec<Option<f64>>) -> Result<()> {
        let step = frame.step;
        ensure!(
            measurements.len() == self.results.measurements.len()
                && measurements.iter().flatten().all(|value| value.is_finite()),
            "invalid measurements at step {step}"
        );
        validate_ranges(
            step,
            frame
                .field_range_um
                .iter()
                .chain(frame.field_ranges_um.values()),
        )?;
        let (counts, arrested) = frame.population_counts(self.results.populations.len())?;
        let total = frame.cells.len();
        write!(self.metrics, "{step},{},{total}", frame.time_min)?;
        if let Some([min, max]) = frame.field_range_um {
            write!(self.metrics, ",{min},{max}")?;
        }
        for (count, arrested) in counts.iter().zip(&arrested) {
            write!(self.metrics, ",{count},{arrested}")?;
        }
        for name in &self.fields {
            // A mismatched producer should fail the run with a diagnostic before publishing the index.
            let [min, max] = frame.field_ranges_um.get(name).with_context(|| {
                format!("missing concentration range for {name} at step {step}")
            })?;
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
    ///
    /// # Parameters
    /// - `self`: Writer containing all completed samples.
    ///
    /// # Returns
    /// Success after both the CSV and timeline have been flushed.
    ///
    /// # Errors
    /// Reports an index serialization or buffered write failure.
    pub(crate) fn finish(mut self) -> Result<()> {
        self.metrics.flush()?;
        let mut index = BufWriter::new(File::create(self.path.join("index.json"))?);
        serde_json::to_writer(&mut index, &self.results)?;
        index.flush()?;
        Ok(())
    }
}
