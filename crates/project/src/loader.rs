//! Read project entries directly from ZIP and publish complete writes atomically.
//! Source text is editable even before it represents a valid simulation.

use crate::{
    EXTENSION,
    manifest::{MANIFEST_NAME, Manifest},
};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

/// Bound archive parsing work before reading the ZIP directory.
const MAX_ARCHIVE_BYTES: u64 = 16 * 1024 * 1024;
/// Bound decoded source and metadata independently of their compressed sizes.
const MAX_MODEL_BYTES: u64 = 8 * 1024 * 1024;
/// The manifest only records versions and a filename.
const MAX_MANIFEST_BYTES: u64 = 16 * 1024;

/// One project with an editable source document and validated archive metadata.
pub struct Project {
    /// Verbatim UTF-8 model source. Parsing is the runtime's responsibility.
    pub model: String,
    /// Retained metadata so replacing source text preserves its internal name.
    manifest: Manifest,
}

impl Project {
    /// Wrap an authored model in the current project format.
    ///
    /// # Parameters
    /// - `model`: Source text to store verbatim.
    ///
    /// # Returns
    /// An editable project that can be saved or validated by its caller.
    pub fn new(model: String) -> Self {
        // New projects use the current versions regardless of the source's previous filename.
        Self {
            model,
            manifest: Manifest::default(),
        }
    }

    /// Read a validated container and its source without extracting ZIP entries.
    ///
    /// # Parameters
    /// - `path`: Path to a project archive.
    ///
    /// # Returns
    /// The model and its metadata, ready for editing or runtime validation.
    ///
    /// # Errors
    /// Reports unreadable, corrupt, oversized, incomplete or incompatible archives.
    pub fn open(path: &Path) -> Result<Self> {
        let file =
            File::open(path).with_context(|| format!("opening project {}", path.display()))?;
        // Bound central-directory work with the actual archive file size.
        ensure!(
            file.metadata()?.len() <= MAX_ARCHIVE_BYTES,
            "project archive exceeds {MAX_ARCHIVE_BYTES} bytes"
        );
        let mut zip = ZipArchive::new(file).context("reading project ZIP")?;
        // The ZIP name index can collapse duplicates. Check the directory's original count.
        ensure!(
            !zip.has_duplicate_names(),
            "project archive contains duplicate entries"
        );
        let manifest = read_entry(&mut zip, MANIFEST_NAME, MAX_MANIFEST_BYTES)?;
        let manifest: Manifest = toml::from_str(&manifest).context("parsing project soma.toml")?;
        // Check the archive contract before addressing source by its declared name.
        manifest.validate()?;
        let model = read_entry(&mut zip, &manifest.model, MAX_MODEL_BYTES)?;
        // Version one owns only the manifest and the single model document.
        ensure!(zip.len() == 2, "unexpected entries in project archive");
        zip.validate_header_consistency()
            .context("checking project ZIP headers")?;
        Ok(Self { model, manifest })
    }

    /// Read the filename used to label the original model in diagnostics.
    ///
    /// # Parameters
    /// - `self`: Open or newly created project.
    ///
    /// # Returns
    /// The model's name inside the archive.
    pub fn model_name(&self) -> &str {
        &self.manifest.model
    }

    /// Write a new archive without overwriting any existing destination.
    ///
    /// # Parameters
    /// - `self`: Project to serialize.
    /// - `path`: New `.somaproj` path with an existing parent directory.
    ///
    /// # Returns
    /// Success after publishing the complete archive.
    ///
    /// # Errors
    /// Reports invalid input, I/O errors, or an existing destination.
    pub fn create(&self, path: &Path) -> Result<()> {
        // Let the filesystem protect the destination even if another process creates it.
        self.stage(path)?
            .persist_noclobber(path)
            .context("creating project archive")?;
        Ok(())
    }

    /// Replace the destination with a complete archive containing the current model.
    ///
    /// # Parameters
    /// - `self`: Edited project to serialize.
    /// - `path`: Destination whose replacement the caller has authorized.
    ///
    /// # Returns
    /// Success after publishing the complete archive.
    ///
    /// # Errors
    /// Reports invalid input or I/O errors before a successful replacement.
    pub fn save(&self, path: &Path) -> Result<()> {
        // The original stays readable until the complete replacement is ready.
        self.stage(path)?
            .persist(path)
            .context("saving project archive")?;
        Ok(())
    }

    /// Write both entries into a temporary sibling before changing the destination.
    ///
    /// # Parameters
    /// - `self`: Project whose current source and metadata will be stored.
    /// - `path`: Final path used to choose the staging directory.
    ///
    /// # Returns
    /// A finished, synchronized ZIP awaiting publication.
    ///
    /// # Errors
    /// Reports invalid metadata, an oversized model, or a staging failure.
    fn stage(&self, path: &Path) -> Result<tempfile::NamedTempFile> {
        ensure!(
            path.extension()
                .is_some_and(|extension| extension == EXTENSION),
            "expected .{EXTENSION} project path"
        );
        self.manifest.validate()?;
        ensure!(
            self.model.len() as u64 <= MAX_MODEL_BYTES,
            "project model exceeds {MAX_MODEL_BYTES} bytes"
        );
        // A bare relative filename has an empty parent path, meaning the current directory.
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut temp = tempfile::NamedTempFile::new_in(parent)
            .context("staging project in destination directory")?;
        let mut zip = ZipWriter::new(temp.as_file_mut());
        // Stored entries keep the archive predictable. The reader also accepts Deflate.
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        zip.start_file(MANIFEST_NAME, options)?;
        zip.write_all(toml::to_string(&self.manifest)?.as_bytes())?;
        zip.start_file(&self.manifest.model, options)?;
        zip.write_all(self.model.as_bytes())?;
        // Finish the directory and CRCs before the destination can become visible.
        zip.finish()?.sync_all()?;
        Ok(temp)
    }
}

/// Read one bounded UTF-8 file and verify its stream against ZIP metadata.
///
/// # Parameters
/// - `zip`: Open project archive.
/// - `name`: Exact expected entry name.
/// - `limit`: Maximum decoded byte count.
///
/// # Returns
/// The original decoded text.
///
/// # Errors
/// Reports missing, unreadable, corrupt, oversized or non-UTF-8 entries.
fn read_entry(zip: &mut ZipArchive<File>, name: &str, limit: u64) -> Result<String> {
    let mut entry = zip
        .by_name(name)
        .with_context(|| format!("opening project entry {name}"))?;
    ensure!(
        entry.is_file(),
        "project entry {name} must be a regular file"
    );
    let declared_size = entry.size();
    ensure!(
        declared_size <= limit,
        "project entry {name} exceeds {limit} bytes"
    );
    let mut text = String::new();
    // Limit actual output too and allow one extra byte so a file at the limit reaches its CRC check.
    entry
        .by_ref()
        .take(limit + 1)
        .read_to_string(&mut text)
        .with_context(|| format!("reading project entry {name}"))?;
    ensure!(
        text.len() as u64 == declared_size,
        "invalid decoded size for project entry {name}"
    );
    Ok(text)
}
