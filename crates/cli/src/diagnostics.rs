//! Render structured Soma validation errors at the terminal boundary.
//!
//! The runtime retains original bytes and stable codes for all callers. Only
//! the CLI chooses the source excerpt format and handles ordinary error chains.

// Build the excerpt only at the terminal boundary.
use miette::{
    GraphicalReportHandler, GraphicalTheme, LabeledSpan, MietteDiagnostic, NamedSource, Report,
};
// Downcast only to the runtime error that owns the original source and its span.
use somasim_runtime::SomaSourceError;

/// Print a command failure to stderr. Prefer an annotated excerpt when the
/// runtime provides a span tied to a Soma document.
///
/// # Parameters
/// - `error`: Owned failure from CLI dispatch. Source text can move into the report.
///
/// # Returns
/// Completes after writing the report or the ordinary error chain.
pub(super) fn print(error: anyhow::Error) {
    // Consume the error so the report can reuse its captured source without copying it.
    let source_error = match error.downcast::<SomaSourceError>() {
        // Only source errors with a verified value location get an annotated report.
        Ok(error) => error,
        // Preserve existing output for I/O, YAML, and other unannotated failures.
        Err(error) => {
            // Include the cause chain as before.
            eprintln!("Error: {error:?}");
            // No original source excerpt is available for this error.
            return;
        }
    };

    // Give Miette the original diagnostic details independently of their rendering.
    let diagnostic = MietteDiagnostic::new(source_error.diagnostic.message)
        // Keep the shared numerical error code visible at the top of the report.
        .with_code(source_error.diagnostic.code)
        // Highlight the quantity using the original UTF-8 byte offsets.
        .with_label(LabeledSpan::at(
            source_error.diagnostic.span,
            "unstable at this interval",
        ))
        // Keep the guidance separate so it appears after the excerpt.
        .with_help(source_error.help);
    // Name the excerpt with the display filename and attach the exact authored bytes.
    let report = Report::new(diagnostic)
        // Move the captured buffer without resolving the original file path again.
        .with_source_code(NamedSource::new(source_error.label, source_error.source));
    // Render once before writing so an excerpt failure does not produce partial output.
    let mut rendered = String::new();
    // Use plain characters and no terminal styling for redirected output and logs.
    let renderer = GraphicalReportHandler::new_themed(GraphicalTheme::none());
    // Keep the message visible even if the formatter cannot derive an excerpt.
    if renderer
        .render_report(&mut rendered, report.as_ref())
        .is_err()
    {
        // Display can still carry the report's reason for failure.
        eprintln!("Error: {report}");
    } else {
        // The renderer includes its own line endings.
        eprint!("{rendered}");
    }
}
