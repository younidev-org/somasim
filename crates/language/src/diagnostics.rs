//! Source diagnostics for the version header.
//!
//! Keep error categories and byte ranges available to callers independently of
//! the recovery message. A caller can label the original source range and use
//! the same message in its terminal or editor.

// Name the supported version from the header contract in every recovery message.
use crate::LANGUAGE_VERSION;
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
                    formatter,
                    "missing language header. Start the file with `language {LANGUAGE_VERSION};`"
                )
            }
            // A partially authored header needs a syntactically valid version and terminator.
            VersionErrorKind::Malformed => {
                // Give the valid v1 form for authors editing a v1 source.
                write!(
                    formatter,
                    "malformed language header. Use `language {LANGUAGE_VERSION};` for a v{LANGUAGE_VERSION} source file"
                )
            }
            // A valid header from another grammar requires compatible tooling.
            VersionErrorKind::Unsupported => {
                // Keep formatting total even if an unsupported error lacks its spelling.
                let version = self.found.as_deref().unwrap_or("unknown");
                // Refer the author to a compatible build or source migration.
                write!(
                    formatter,
                    "unsupported language version {version}. This build supports `language {LANGUAGE_VERSION};`. Open the file with a SomaSim build that supports version {version}, or use a converter to migrate the source"
                )
            }
        }
    }
}

// Allow callers to propagate version failures through ordinary Rust error chains.
impl std::error::Error for VersionError {}
