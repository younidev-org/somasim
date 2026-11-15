//! Test the version reader through its public interface. These fixtures isolate
//! header syntax and source locations from the later declaration parser.

// Use the same reader and categories that a source adapter sees.
use somasim_language::{VersionErrorKind, read_version};

/// Check that leading and interleaved trivia leave the body slice intact.
///
/// # Returns
/// Completes when the returned byte offset starts exactly after the semicolon.
///
/// # Panics
/// Panics if the header is rejected or the offset changes the body slice.
// Exercise the public success path with multibyte source before the header.
#[test]
fn accepts_the_v1_header_and_leaves_the_body_for_the_parser() {
    // A Unicode comment distinguishes byte offsets from character indices.
    let source = "# µm model\n language # version\n 1 ;\nenvironment {}";
    // Accept trivia around the keyword, version, and terminator.
    let body = read_version(source).unwrap();
    // Preserve the newline so a later parser can account for it in source locations.
    assert_eq!(&source[body..], "\nenvironment {}");
}

/// Check that a complete unsupported header takes precedence over invalid body syntax.
///
/// # Returns
/// Completes when each error labels the original version and gives recovery guidance.
///
/// # Panics
/// Panics if a version is accepted or the category, location, or message is wrong.
// Exercise both representable versions and a digit sequence beyond the integer width.
#[test]
fn rejects_unknown_versions_before_reading_the_body() {
    // Include zero, a newer version, and a version too wide for u32.
    for version in ["0", "2", "999999999999999999999999"] {
        // The body is invalid even though the version header is complete.
        let source = format!("# µm\nlanguage {version}; invalid body {{");
        // The reader must stop before attempting to interpret the body.
        let error = read_version(&source).unwrap_err();
        // Distinguish lack of support from incomplete authoring.
        assert_eq!(error.kind, VersionErrorKind::Unsupported);
        // Label the entire original number even when it cannot fit in u32.
        assert_eq!(&source[error.span.clone()], version);
        // Use the same recovery text shown by callers through Display.
        let message = error.to_string();
        // Tell the author which version was encountered.
        assert!(message.contains(version));
        // Tell the author which source version the current build reads.
        assert!(message.contains("language 1;"));
        // Include migration as a recovery path.
        assert!(message.contains("converter"));
    }
}

/// Check the distinction between a missing header and malformed header syntax.
///
/// # Returns
/// Completes when all invalid inputs have a category, a sliceable range, and
/// guidance showing the supported header form.
///
/// # Panics
/// Panics if an input is accepted or any diagnostic expectation fails.
// Exercise the incomplete and invalid forms likely to occur during editing.
#[test]
fn diagnoses_missing_and_malformed_headers() {
    // Cover empty input, longer tokens, noncanonical numbers, and missing terminators.
    for (source, kind) in [
        ("", VersionErrorKind::Missing),
        ("# no header\nenvironment {}", VersionErrorKind::Missing),
        ("languages 1;", VersionErrorKind::Missing),
        ("language1;", VersionErrorKind::Missing),
        ("language", VersionErrorKind::Malformed),
        ("language ;", VersionErrorKind::Malformed),
        ("language 01;", VersionErrorKind::Malformed),
        ("language +1;", VersionErrorKind::Malformed),
        ("language 1.0;", VersionErrorKind::Malformed),
        ("language 1", VersionErrorKind::Malformed),
        ("language 2", VersionErrorKind::Malformed),
    ] {
        // Every input is invalid even without a declaration body.
        let error = read_version(source).unwrap_err();
        // Include the exact input in failures so the broken syntax case is identifiable.
        assert_eq!(error.kind, kind, "{source}");
        // Allow an empty EOF span while requiring valid UTF-8 slice boundaries.
        assert!(source.get(error.span.clone()).is_some(), "{source}");
        // Missing and malformed cases both show the correct v1 header form.
        assert!(error.to_string().contains("language 1;"), "{source}");
    }
}

/// Keep the reference sources aligned with the supported version.
///
/// # Returns
/// Completes when both examples have a supported header.
///
/// # Panics
/// Panics if either reference file has an invalid or unsupported header.
// Check the shipped files directly so the test follows changes to the examples.
#[test]
fn reference_examples_declare_the_supported_version() {
    // Cover the minimal and coupled examples using the same entry point.
    for source in [
        include_str!("../examples/founder.soma"),
        include_str!("../examples/coupled.soma"),
    ] {
        // Only the header belongs to this reader. Declaration coverage comes from the grammar.
        assert!(read_version(source).is_ok());
    }
}
