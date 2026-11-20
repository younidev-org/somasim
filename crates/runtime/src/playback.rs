//! Resolve archived playback assets by published step and field name. The viewer reads
//! the same serial datasets as ParaView, so rendering does not require a second export.

use crate::{
    Run,
    results::{LENGTH_UNIT, SCHEMA_VERSION},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use somasim_model::Region;
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

/// Static assets associated with a completed run.
#[derive(Debug, Default, Serialize)]
pub struct PlaybackAssets {
    /// Field names with an exported point lattice.
    pub fields: Vec<String>,
    /// Authored overlays in physical coordinates in µm.
    pub regions: Vec<Region>,
}

#[derive(Deserialize)]
struct RegionMetadata {
    schema_version: u32,
    length_unit: String,
    regions: Vec<Region>,
}

impl Run {
    /// List fields with VTK samples and read the authored overlays.
    /// Historical archives can omit either asset.
    ///
    /// # Parameters
    /// - `self`: Run with a finalized result index.
    ///
    /// # Returns
    /// Field names and static region geometry for Studio.
    ///
    /// # Errors
    /// Reports invalid results, unsupported region metadata, or unreadable assets.
    pub fn playback_assets(&self) -> Result<PlaybackAssets> {
        let results = self.results()?;
        let directory = self.playback_directory()?;
        let mut fields = Vec::new();
        if let Some(first) = results.snapshots.first() {
            for name in first.field_ranges_um.keys() {
                // Some fields have summary values but no active lattice.
                if field_stem(name)
                    .is_ok_and(|stem| directory.join(format!("{stem}.pvd")).is_file())
                {
                    fields.push(name.clone());
                }
            }
            if first.field_range_um.is_some()
                && directory.join("oxygen.pvd").is_file()
                && !fields.iter().any(|name| name == "oxygen")
            {
                fields.push("oxygen".into());
            }
        }
        let regions = match read_asset(&directory, "regions.json")? {
            Some(bytes) => {
                let data: RegionMetadata =
                    serde_json::from_slice(&bytes).context("reading VTK region metadata")?;
                ensure!(
                    data.schema_version == SCHEMA_VERSION && data.length_unit == LENGTH_UNIT,
                    "unsupported VTK region metadata"
                );
                data.regions
            }
            None => Vec::new(),
        };
        Ok(PlaybackAssets { fields, regions })
    }

    /// Read a serial VTK dataset for a published timeline step.
    ///
    /// # Parameters
    /// - `self`: Run with a finalized result index.
    /// - `step`: Exact sampled step from that index.
    /// - `field`: Field name for ImageData, or omission for cell PolyData.
    ///
    /// # Returns
    /// Export bytes, or omission for an archived cell frame without serial PolyData.
    ///
    /// # Errors
    /// Reports an unpublished step, a field without an export, or an unreadable file.
    pub fn playback_dataset(&self, step: u32, field: Option<&str>) -> Result<Option<Vec<u8>>> {
        let results = self.results()?;
        let snapshot = results
            .snapshots
            .iter()
            .find(|entry| entry.step == step)
            .with_context(|| format!("unknown snapshot step {step}"))?;
        let directory = self.playback_directory()?;
        let Some(field) = field else {
            return read_asset(&directory, &format!("cells-{step}.vtp"));
        };
        let stem = if snapshot.field_ranges_um.contains_key(field) {
            field_stem(field)?
        } else if field == "oxygen" && snapshot.field_range_um.is_some() {
            "oxygen".to_owned()
        } else {
            anyhow::bail!("unknown field {field} at step {step}");
        };
        let bytes = read_asset(&directory, &format!("{stem}-{step}.vti"))?
            .with_context(|| format!("no VTK export for field {field} at step {step}"))?;
        Ok(Some(bytes))
    }

    /// Keep resolved export paths within the run, including relocated archives.
    fn playback_directory(&self) -> Result<PathBuf> {
        let directory = self.exports()?;
        let resolved = match directory.canonicalize() {
            Ok(directory) => directory,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(directory),
            Err(error) => return Err(error).context("finding the playback export directory"),
        };
        ensure!(
            resolved.starts_with(self.root.canonicalize()?),
            "playback export directory must be inside the run"
        );
        Ok(resolved)
    }
}

/// Accept only authored identifier characters before building a relative export name.
fn field_stem(name: &str) -> Result<String> {
    ensure!(
        name.starts_with(|character: char| character.is_ascii_lowercase())
            && name.bytes().all(|byte| byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || matches!(byte, b'_' | b'-')),
        "invalid exported field name"
    );
    Ok(format!("field-{name}"))
}

/// Read only regular files contained in the selected run's export directory.
fn read_asset(directory: &Path, name: &str) -> Result<Option<Vec<u8>>> {
    let path = directory.join(name);
    let resolved = match path.canonicalize() {
        Ok(path) => path,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("finding VTK asset {name}")),
    };
    ensure!(
        resolved.parent() == Some(directory.canonicalize()?.as_path()) && resolved.is_file(),
        "VTK asset {name} must be a regular file in the export directory"
    );
    fs::read(resolved)
        .map(Some)
        .with_context(|| format!("reading VTK asset {name}"))
}
