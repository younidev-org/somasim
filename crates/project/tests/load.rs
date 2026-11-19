//! Check versioned archives at the project boundary independently of the engine.

use somasim_project::Project;
use std::{
    fs,
    io::{Cursor, Write},
};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

/// A minimal current manifest used to vary the container independently of its model.
const MANIFEST: &str = "format_version = 1\nlanguage_version = 1\nmodel = \"model.soma\"\n";

/// Preserve published content across normal saves and rejected attempts to create twice.
#[test]
fn project_save_round_trips_and_create_protects_existing_file() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("test.somaproj");
    let mut project = Project::new("# µm\nCELL example:\n".into());
    project.create(&path).unwrap();
    assert!(Project::new("replacement".into()).create(&path).is_err());
    assert_eq!(Project::open(&path).unwrap().model, project.model);
    project.model.push_str("    Diameter = 5 um\n");
    project.save(&path).unwrap();
    assert_eq!(Project::open(&path).unwrap().model, project.model);
}

/// Refuse invalid metadata and ambiguous entries before publishing any model.
#[test]
fn rejects_missing_duplicate_invalid_and_incompatible_entries() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("invalid.somaproj");
    let mut duplicate = archive(
        &[
            ("soma.toml", MANIFEST),
            ("model.soma", "cell"),
            ("other.soma", "duplicate"),
        ],
        CompressionMethod::Stored,
    );
    // ZIP writers reject duplicate names. Replace equal-width names in both headers
    // to exercise the reader's duplicate check with an ambiguous central directory.
    for offset in (0..duplicate.len() - "other.soma".len()).rev() {
        if duplicate[offset..].starts_with(b"other.soma") {
            duplicate[offset..offset + "model.soma".len()].copy_from_slice(b"model.soma");
        }
    }
    let bad_path = MANIFEST.replace("model.soma", "../model.soma");
    let bad_windows_path = MANIFEST.replace("model.soma", "C:/model.soma");
    let old_format = MANIFEST.replace("format_version = 1", "format_version = 2");
    let old_language = MANIFEST.replace("language_version = 1", "language_version = 2");
    for (bytes, expected) in [
        (
            archive(&[("model.soma", "")], CompressionMethod::Stored),
            "soma.toml",
        ),
        (
            archive(&[("soma.toml", MANIFEST)], CompressionMethod::Stored),
            "model.soma",
        ),
        (duplicate, "duplicate entries"),
        (
            archive(
                &[("soma.toml", &bad_path), ("model.soma", "")],
                CompressionMethod::Stored,
            ),
            "invalid project model path",
        ),
        (
            archive(
                &[("soma.toml", &bad_windows_path), ("model.soma", "")],
                CompressionMethod::Stored,
            ),
            "invalid project model path",
        ),
        (
            archive(
                &[("soma.toml", &old_format), ("model.soma", "")],
                CompressionMethod::Stored,
            ),
            "unsupported project format version",
        ),
        (
            archive(
                &[("soma.toml", &old_language), ("model.soma", "")],
                CompressionMethod::Stored,
            ),
            "unsupported project language version",
        ),
        (
            archive(
                &[
                    ("soma.toml", MANIFEST),
                    ("model.soma", ""),
                    ("extra.soma", ""),
                ],
                CompressionMethod::Stored,
            ),
            "unexpected entries",
        ),
        (b"This is not an archive".to_vec(), "reading project ZIP"),
    ] {
        fs::write(&path, bytes).unwrap();
        let error = Project::open(&path)
            .err()
            .expect("invalid projects must be rejected");
        assert!(format!("{error:#}").contains(expected), "{error:#}");
    }
}

/// Read standard Deflate entries and reject damage to an otherwise valid archive.
#[test]
fn reads_deflate_and_rejects_corrupt_payload() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("compressed.somaproj");
    let entries = [("soma.toml", MANIFEST), ("model.soma", "# payload")];
    fs::write(&path, archive(&entries, CompressionMethod::Deflated)).unwrap();
    assert_eq!(Project::open(&path).unwrap().model, "# payload");

    let mut corrupt = archive(&entries, CompressionMethod::Stored);
    // Change only the stored data so the directory still reads and the CRC must fail.
    let payload = corrupt
        .windows(b"# payload".len())
        .position(|bytes| bytes == b"# payload")
        .unwrap();
    corrupt[payload + 2] ^= 1;
    fs::write(&path, corrupt).unwrap();
    let error = Project::open(&path)
        .err()
        .expect("corrupt project model must fail");
    assert!(
        format!("{error:#}").contains("reading project entry model.soma"),
        "{error:#}"
    );
}

/// Generate test archives with caller-selected entries and ZIP compression.
fn archive(entries: &[(&str, &str)], method: CompressionMethod) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(method);
    for &(name, contents) in entries {
        writer.start_file(name, options).unwrap();
        writer.write_all(contents.as_bytes()).unwrap();
    }
    writer.finish().unwrap().into_inner()
}
