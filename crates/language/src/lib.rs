//! Provide the Soma source boundary for the shared model and for language tools.
//!
//! The standalone entry point accepts headerless declarations and lowers them
//! into model inputs. Numerical validation and execution belong to downstream
//! crates. The historical header reader is separate so callers inspecting old
//! drafts can obtain version diagnostics without invoking the standalone parser.

// Keep the ordered, spanned tree internal to parsing and lowering.
mod ast;
// Normalize source layout before interpreting declaration boundaries.
mod lexer;
// Translate parsed declarations to the shared model.
mod lowering;
// Establish structural blocks and assignments before checking their meaning.
mod parser;

// Normalize literal dimensions at the source-to-model boundary.
mod quantity;

/// Shared Soma source tokens for parsing, lowering, and language tooling.
pub mod syntax;

// Keep the historical reader tied to the same shared token definitions.
use syntax::{symbol, word};

// Own header diagnostics here so callers can report version errors without a body parser.
mod diagnostics;

/// Source diagnostics for standalone declarations and historical version headers.
pub use diagnostics::{Diagnostic, RelatedSpan, VersionError, VersionErrorKind};

/// Lower the standalone declaration language into the shared source model.
pub use lowering::parse_model;

/// Lower the model while preserving the value span used for numerical diagnostics.
pub use lowering::{SpannedModel, parse_model_with_spans};

/// Lower a complete model or return the diagnostics collected during syntax recovery.
pub use lowering::parse_model_with_diagnostics;

/// Version of the Soma source contract used in run metadata and accepted by the
/// historical reader. Engine, manifest, and result schema versions are independent.
pub const LANGUAGE_VERSION: u32 = 1;

/// Read the historical version header for callers that inspect earlier drafts.
/// This entry point accepts ASCII whitespace and line comments between header
/// tokens. It reads the version as an unsigned decimal integer with canonical
/// spelling, including a single zero token when identifying an unsupported version.
///
/// # Parameters
/// - `source`: Complete UTF-8 source, including leading whitespace and comments.
///
/// # Returns
/// The byte offset immediately after the header semicolon. It can equal the
/// buffer length. Any following whitespace or comments belong to the body.
///
/// # Errors
/// Reports a missing keyword, a malformed version or terminator, or an
/// unsupported version. A version must have a complete header before it can be
/// reported as unsupported.
pub fn read_version(source: &str) -> Result<usize, VersionError> {
    // Find the opening token in the original buffer so spans include leading trivia.
    let start = skip_trivia(source, 0);
    // Only an opening language keyword can select a grammar for the document.
    let Some(after_keyword) = source[start..].strip_prefix(word::LEGACY_HEADER) else {
        // Point to the first source character that needs a header before it.
        return Err(VersionError::at(source, VersionErrorKind::Missing, start));
    };
    // Require trivia between the keyword and version. An exact keyword at EOF
    // falls through to the missing version check.
    if !after_keyword.is_empty()
        // Allow comments here so the header follows the same trivia rules as its body.
        && !after_keyword.starts_with(|ch: char| ch.is_ascii_whitespace() || ch == symbol::COMMENT)
    {
        // A longer token beginning with the keyword does not introduce a header.
        return Err(VersionError::at(source, VersionErrorKind::Missing, start));
    }

    // Translate the keyword suffix back to an absolute byte offset before skipping trivia.
    let version_start = skip_trivia(source, source.len() - after_keyword.len());
    // Count only ASCII digits so the end always lands on a UTF-8 character boundary.
    let version_end = version_start
        // Count the digit prefix independently of the numeric representation's width.
        + source[version_start..]
            // Digits are ASCII, so the number of matched bytes is the end offset delta.
            .bytes()
            // Stop at the first separator or invalid suffix without stepping into UTF-8 text.
            .take_while(u8::is_ascii_digit)
            // Preserve the full token even if it is too wide to parse as an integer.
            .count();
    // Keep the original spelling for canonical-form checks and diagnostics.
    let version = &source[version_start..version_end];
    // Require a digit and use a single spelling for every version number.
    if version.is_empty() || (version.len() > 1 && version.starts_with(symbol::ZERO_DIGIT)) {
        // Point at the version token or where its first digit was expected.
        return Err(VersionError::at(
            // Keep error offsets relative to the original document.
            source,
            // The opening keyword was recognized, so the header is malformed.
            VersionErrorKind::Malformed,
            // The version starts after any comments or whitespace.
            version_start,
        ));
    }

    // Finish checking the header before deciding whether the version is supported.
    let terminator = skip_trivia(source, version_end);
    // This also catches suffixes such as the decimal point in `1.0`.
    if !source[terminator..].starts_with(symbol::LEGACY_TERMINATOR) {
        // Point at the unexpected character or EOF where the semicolon should go.
        return Err(VersionError::at(
            // Preserve the caller's complete source for UTF-8 span calculation.
            source,
            // An incomplete header cannot select a grammar.
            VersionErrorKind::Malformed,
            // Use the position after the version and any intervening trivia.
            terminator,
        ));
    }
    // Out-of-range integers are also unsupported. Preserve their spelling in the diagnostic.
    if version.parse::<u32>() != Ok(LANGUAGE_VERSION) {
        // Keep the complete numeric token available to callers that render source labels.
        return Err(VersionError {
            // Keep complete unsupported headers distinct from incomplete edits.
            kind: VersionErrorKind::Unsupported,
            // Underline only the version digits.
            span: version_start..version_end,
            // Own the spelling so the diagnostic can outlive the source borrow.
            found: Some(version.into()),
        });
    }
    // The semicolon is one byte. Leave the following body untouched.
    Ok(terminator + 1)
}

/// Skip consecutive runs of ASCII whitespace and line comments when looking
/// for a header token. Comments may contain arbitrary UTF-8 text.
///
/// # Parameters
/// - `source`: Original UTF-8 buffer.
/// - `offset`: Starting byte offset on a character boundary within the buffer
///   or at its end.
///
/// # Returns
/// The absolute byte offset of the next nontrivia character, or the buffer length.
fn skip_trivia(source: &str, mut offset: usize) -> usize {
    // A line comment can be followed by another run of whitespace and comments.
    loop {
        // Match the grammar's ASCII whitespace without trimming Unicode source text.
        let rest = source[offset..].trim_start_matches(|ch: char| ch.is_ascii_whitespace());
        // Keep the offset relative to the complete buffer after trimming.
        offset = source.len() - rest.len();
        // Only a leading hash starts a comment at this point.
        if !rest.starts_with(symbol::COMMENT) {
            // Return the next token boundary or EOF to the header reader.
            return offset;
        }
        // Stop at either line ending and let the next iteration consume it as
        // whitespace. A comment reaching EOF advances to the buffer length.
        offset += rest
            // End a comment at either part of CRLF or at a standalone CR or LF.
            .find([symbol::NEWLINE, symbol::CARRIAGE_RETURN])
            // A comment without a line ending consumes the rest of the input.
            .unwrap_or(rest.len());
    }
}
