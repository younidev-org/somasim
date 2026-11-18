//! Render structured Soma source errors at the terminal boundary.
//!
//! The runtime retains original bytes and stable codes for all callers. Only
//! the CLI chooses the source excerpt format and handles ordinary error chains.

// Build the excerpt only at the terminal boundary.
use miette::{
    GraphicalReportHandler, GraphicalTheme, LabeledSpan, MietteDiagnostic, NamedSource, Report,
};
// Downcast only to the runtime error that owns the original source and its span.
use somasim_runtime::SomaSourceError;
// Share the document between recovered reports without copying its text.
use std::sync::Arc;

/// Print a command failure to stderr. Prefer an annotated excerpt when the
/// runtime provides source locations tied to a Soma document.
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

    // Every diagnostic and related location refers to this one source document.
    let source = Arc::new(NamedSource::new(source_error.label, source_error.source));
    // Use plain characters and no terminal styling for redirected output and logs.
    let renderer = GraphicalReportHandler::new_themed(GraphicalTheme::none());
    // Print complete reports in the order that parsing or validation returned them.
    for diagnostic in source_error.diagnostics {
        // Mark the primary failure explicitly even when a related span appears earlier.
        let primary = LabeledSpan::new_primary_with_span(
            // A label keeps the location visible for zero-width insertion points.
            Some("here".into()),
            // Miette reads bytes from the original document, independent of character columns.
            diagnostic.span.clone(),
        );
        // Keep secondary labels under the same named source as the primary location.
        let labels = std::iter::once(primary).chain(
            diagnostic
                .related
                .iter()
                // Keep the string separate from the byte range until rendering.
                .map(|related| LabeledSpan::at(related.span.clone(), related.label)),
        );
        // Preserve the same stable codes used by the parser, lowerer, and numerical validator.
        let mut report = MietteDiagnostic::new(&diagnostic.message)
            // Give users and tests a consistent identifier for this error.
            .with_code(diagnostic.code)
            // Annotate the primary error and any earlier declarations that explain it.
            .with_labels(labels);
        // Some validation failures include a separate recovery instruction.
        if let Some(help) = diagnostic.help {
            // Present the recommendation after the excerpt.
            report = report.with_help(help);
        }
        // Reuse the same source snapshot even when parser recovery found several failures.
        let report = Report::new(report).with_source_code(Arc::clone(&source));
        // Render fully before writing so a failed excerpt cannot produce partial output.
        let mut rendered = String::new();
        // Retain the primary location if the graphical handler cannot derive an excerpt.
        if renderer
            .render_report(&mut rendered, report.as_ref())
            .is_err()
        {
            // Use the same compact representation available to the runtime.
            eprintln!(
                "Error: {}",
                diagnostic.render(source.inner(), source.name())
            );
        } else {
            // The graphical report includes its own line endings.
            eprint!("{rendered}");
        }
    }
}
