//! Versioned source contract for the Soma language.
//!
//! Read the header before lexing the declaration body so an unsupported version
//! produces a version error even when its syntax differs from v1.
//! The header reader operates on the original UTF-8 buffer. Its return offset
//! and diagnostic spans use byte indices in that same buffer.

// Own header diagnostics here so callers can report version errors without a body parser.
mod diagnostics;

/// The reason and source location reported when version selection fails.
pub use diagnostics::{VersionError, VersionErrorKind};

/// The accepted version in the source header, independent of the engine release,
/// project manifest format, and saved result schema.
pub const LANGUAGE_VERSION: u32 = 1;

/// Select the source grammar before lexing or interpreting declarations. Accept
/// ASCII whitespace and line comments between header tokens. Read the version as
/// an unsigned decimal integer written without leading zeroes.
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
    let Some(after_keyword) = source[start..].strip_prefix("language") else {
        // Point to the first source character that needs a header before it.
        return Err(VersionError::at(source, VersionErrorKind::Missing, start));
    };
    // Require trivia between the keyword and version. An exact keyword at EOF
    // falls through to the missing version check.
    if !after_keyword.is_empty()
        // Allow comments here so the header follows the same trivia rules as its body.
        && !after_keyword.starts_with(|ch: char| ch.is_ascii_whitespace() || ch == '#')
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
            .bytes()
            .take_while(u8::is_ascii_digit)
            .count();
    // Keep the original spelling for canonical-form checks and diagnostics.
    let version = &source[version_start..version_end];
    // Require a digit and use a single spelling for every version number.
    if version.is_empty() || (version.len() > 1 && version.starts_with('0')) {
        // Point at the version token or where its first digit was expected.
        return Err(VersionError::at(
            source,
            // The opening keyword was recognized, so the header is malformed.
            VersionErrorKind::Malformed,
            version_start,
        ));
    }

    // Finish checking the header before deciding whether the version is supported.
    let terminator = skip_trivia(source, version_end);
    // This also catches suffixes such as the decimal point in `1.0`.
    if !source[terminator..].starts_with(';') {
        // Point at the unexpected character or EOF where the semicolon should go.
        return Err(VersionError::at(
            source,
            // An incomplete header cannot select a grammar.
            VersionErrorKind::Malformed,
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
        if !rest.starts_with('#') {
            // Return the next token boundary or EOF to the header reader.
            return offset;
        }
        // Stop at either line ending and let the next iteration consume it as
        // whitespace. A comment reaching EOF advances to the buffer length.
        offset += rest.find(['\n', '\r']).unwrap_or(rest.len());
    }
}
