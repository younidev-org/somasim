//! Report standalone source and historical header failures with UTF-8 byte spans.
//!
//! Source consumers need stable categories and locations even when terminal
//! wording changes. The diagnostics retain those fields independently of the
//! message. Terminal rendering derives line and column only at presentation time.

// Name the supported version from the header contract in every recovery message.
use crate::{
    LANGUAGE_VERSION,
    syntax::{symbol, word},
};
// Use standard formatting and half-open ranges without a renderer dependency.
use std::{fmt, ops::Range};

/// Machine-readable reason the version header was rejected.
// Value semantics let callers compare expected categories and include them in debug output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersionErrorKind {
    /// The first token does not introduce a language header.
    Missing,
    /// The keyword is present, but its version or semicolon is missing or invalid.
    Malformed,
    /// The header is well formed, but the declared version selects an unavailable grammar.
    Unsupported,
}

/// A version-header failure tied to the original source. Own the spelling
/// needed to render an unsupported-version message after the source borrow ends.
// Value comparisons include the location and version spelling when present.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionError {
    /// Category used by callers to distinguish how authoring should recover.
    pub kind: VersionErrorKind,
    /// Half-open UTF-8 byte range in the input passed to the header reader.
    /// Unsupported versions label the whole number. Other errors label one
    /// character or an empty range at EOF.
    pub span: Range<usize>,
    /// Exact decimal token for an unsupported version, even if it overflows `u32`.
    pub(crate) found: Option<String>,
}

// Share the single-character location policy for missing and malformed headers.
impl VersionError {
    /// Build a missing or malformed header error at the next source character.
    /// Use an empty range for incomplete input at the end of the buffer.
    ///
    /// # Parameters
    /// - `source`: Original UTF-8 document used to locate the error.
    /// - `kind`: Missing or malformed header category.
    /// - `offset`: Absolute byte offset on a character boundary or at EOF.
    ///
    /// # Returns
    /// An error whose span can be sliced from the source without splitting a character.
    ///
    /// # Panics
    /// Panics if `offset` is outside the buffer or inside a UTF-8 character.
    pub(crate) fn at(source: &str, kind: VersionErrorKind, offset: usize) -> Self {
        // Measure the full character so source highlighting is safe for Unicode.
        let width = source[offset..].chars().next().map_or(0, char::len_utf8);
        // Keep the category and its position together for the caller.
        Self {
            // Preserve the reader's interpretation of the failure.
            kind,
            // Cover one whole character or the insertion point at EOF.
            span: offset..offset + width,
            // Missing and malformed headers have no supported-version decision to report.
            found: None,
        }
    }
}

// Render recovery guidance without making callers parse prose for the error category or location.
impl fmt::Display for VersionError {
    /// Write the failure and the next step an author can take. A source renderer
    /// can use the span separately to mark the relevant bytes.
    ///
    /// # Parameters
    /// - `self`: Version failure, including the original numeric token when unsupported.
    /// - `formatter`: Destination supplied by Rust's formatting infrastructure.
    ///
    /// # Returns
    /// Success when the recovery message has been written.
    ///
    /// # Errors
    /// Propagates a formatting error if the destination rejects the write.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Match the guidance to the kind of correction the author needs.
        match self.kind {
            // A document without the keyword needs a header before its declarations.
            VersionErrorKind::Missing => {
                // Show a complete header that can be inserted.
                write!(
                    // Stream the formatted recovery directly into the caller's destination.
                    formatter,
                    // Lead with the missing-header diagnosis so an editor can show the same wording.
                    "missing language header. Start the file with `{} {LANGUAGE_VERSION}{}`",
                    // Show the actual accepted prefix rather than a second spelling.
                    word::LEGACY_HEADER,
                    // Include the delimiter so the sample is a complete header.
                    symbol::LEGACY_TERMINATOR
                )
            }
            // A partially authored header needs a syntactically valid version and terminator.
            VersionErrorKind::Malformed => {
                // Give the valid v1 form for authors editing a v1 source.
                write!(
                    // Propagate any formatting failure to the caller.
                    formatter,
                    // Identify invalid syntax separately from an unsupported version.
                    "malformed language header. Use `{} {LANGUAGE_VERSION}{}` for a v{LANGUAGE_VERSION} source file",
                    // Read the supported header spelling from the same source as the reader.
                    word::LEGACY_HEADER,
                    // Include the delimiter that the historical reader requires.
                    symbol::LEGACY_TERMINATOR
                )
            }
            // A valid header from another grammar requires compatible tooling.
            VersionErrorKind::Unsupported => {
                // Keep formatting total even if an unsupported error lacks its spelling.
                let version = self.found.as_deref().unwrap_or("unknown");
                // Refer the author to a compatible build or source migration.
                write!(
                    // Keep control of diagnostic presentation with the caller.
                    formatter,
                    // Report the requested spelling even when it exceeded the integer range.
                    "unsupported language version {version}. This build supports `{} {LANGUAGE_VERSION}{}`. Open the file with a SomaSim build that supports version {version}, or use a converter to migrate the source",
                    // Reuse the executable spelling in the accepted-header example.
                    word::LEGACY_HEADER,
                    // Match the terminator the reader validated before checking the version.
                    symbol::LEGACY_TERMINATOR
                )
            }
        }
    }
}

// Allow callers to propagate version failures through ordinary Rust error chains.
impl std::error::Error for VersionError {}

/// A secondary label for the same model document as the primary diagnostic.
/// Use this for an earlier declaration or assignment that explains the failure.
// Compare secondary locations independently of how a renderer displays them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelatedSpan {
    /// Half-open UTF-8 byte range into the original document.
    pub span: Range<usize>,
    /// Reason this location is related to the primary error.
    pub label: &'static str,
}

/// A source diagnostic for the headerless declaration language. Keep primary
/// and related byte ranges independent of the terminal or editor presentation.
// Value equality lets tests and editor clients compare locations and categories directly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// Stable identifier for tests, CLI output, and editor diagnostics.
    pub code: &'static str,
    /// Primary half-open UTF-8 byte range. An empty range denotes an insertion point.
    pub span: Range<usize>,
    /// Description of the failing source and expected form.
    pub message: String,
    /// Additional labeled ranges into the same document as `span`.
    pub related: Vec<RelatedSpan>,
    /// Optional recovery guidance displayed after the source excerpt.
    pub help: Option<&'static str>,
}

// Keep structured construction and terminal rendering on the same diagnostic type.
impl Diagnostic {
    /// Attach a source location to a language error before discarding parse context.
    ///
    /// # Parameters
    /// - `code`: Stable identifier for the failed check.
    /// - `span`: Byte range into the original buffer.
    /// - `message`: Author-facing reason for the error.
    ///
    /// # Returns
    /// The structured diagnostic for the caller to present.
    pub(crate) fn new(code: &'static str, span: Range<usize>, message: impl Into<String>) -> Self {
        // Keep stable codes and original source positions separate from display text.
        Self {
            // Preserve the machine-readable cause for editor and CLI clients.
            code,
            // Retain original bytes rather than positions in normalized logical text.
            span,
            // Own the message so it can outlive parser-local strings.
            message: message.into(),
            // The caller can add a second location when the cause spans two declarations.
            related: Vec::new(),
            // Keep guidance optional when the error message already explains the correction.
            help: None,
        }
    }

    /// Attach a label to a second location within the original model document.
    /// The current diagnostic keeps its primary span.
    ///
    /// # Parameters
    /// - `self`: Diagnostic whose primary span identifies the rejected source.
    /// - `span`: Half-open UTF-8 byte range into the same document.
    /// - `label`: Explanation of this location's relationship to the error.
    ///
    /// # Returns
    /// The diagnostic with the related label appended.
    pub(crate) fn with_related(mut self, span: Range<usize>, label: &'static str) -> Self {
        // Preserve attachment order for callers that show labels in that order.
        self.related.push(RelatedSpan { span, label });
        // Return the complete diagnostic for the caller to report.
        self
    }

    /// Render a compact terminal diagnostic with a one-based line and Unicode
    /// scalar column. Editors can use the original byte span for their own position format.
    ///
    /// # Parameters
    /// - `self`: Diagnostic carrying a byte span into the source.
    /// - `source`: The UTF-8 buffer used to produce the diagnostic.
    /// - `label`: Model file label supplied by the caller.
    ///
    /// # Returns
    /// A location and message suitable for terminal output. A span start that
    /// cannot index the supplied source falls back to its first position.
    pub fn render(&self, source: &str, label: &str) -> String {
        // Guard against a caller rendering an error against a different source revision.
        let prefix = source.get(..self.span.start).unwrap_or_default();
        // Start at line one and account for the empty line after a trailing line break.
        let line = prefix.lines().count()
            // Rust's line iterator omits that final empty line and yields no line for empty input.
            + usize::from(prefix.is_empty() || prefix.ends_with(symbol::NEWLINE));
        // Count characters only on the line containing the diagnostic start.
        let column = prefix
            // Iterate from the end to locate the last newline without scanning earlier lines.
            .rsplit(symbol::NEWLINE)
            // The first reversed segment is the prefix of the current line.
            .next()
            // An empty prefix maps to the first column.
            .unwrap_or_default()
            // Count Unicode scalars so multibyte UTF-8 characters do not inflate the column.
            .chars()
            // Measure the number of characters preceding the span.
            .count()
            // Convert the offset within the line to a one-based column.
            + 1;
        // Put the stable code outside the message so terminal clients can identify the failure.
        format!("{label}:{line}:{column}: [{}] {}", self.code, self.message)
    }
}
