//! Export the Soma vocabulary used by Studio completion and hover help.

use somasim_language::syntax::editor_tokens;
use std::io::{self, Write};

/// Write one token per line to keep changes to the checked-in catalog easy to review.
///
/// # Parameters
/// - `output`: Destination for the complete JSON array.
///
/// # Errors
/// Returns an error if the destination cannot be written.
fn write_catalog(mut output: impl Write) -> io::Result<()> {
    writeln!(output, "[")?;
    let mut tokens = editor_tokens().peekable();
    while let Some(token) = tokens.next() {
        write!(output, "  ")?;
        serde_json::to_writer(&mut output, &(token.key, token.label, token.detail))?;
        let separator = if tokens.peek().is_some() { "," } else { "" };
        writeln!(output, "{separator}")?;
    }
    writeln!(output, "]")
}

/// Print the current catalog for use by Studio's standalone frontend build.
fn main() -> io::Result<()> {
    write_catalog(io::stdout().lock())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Catch stale editor spellings or help text whenever the Rust vocabulary changes.
    #[test]
    fn studio_catalog_matches_language_tokens() {
        let mut generated = Vec::new();
        write_catalog(&mut generated).unwrap();
        assert!(
            generated == include_bytes!("../src/editor-tokens.json"),
            "Regenerate the Studio token catalog using the command in the language source README"
        );
    }
}
