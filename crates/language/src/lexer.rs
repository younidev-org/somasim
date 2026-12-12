//! Form logical lines for the indentation parser.
//!
//! Layout gives blocks their structure, while a list may span several physical
//! lines. This pass removes comments and joins list continuations before the
//! parser checks indentation. Byte offsets stay relative to the original
//! buffer so normalization never moves an editor or terminal diagnostic.

// Use the shared spellings and return source diagnostics before constructing the tree.
use crate::{Diagnostic, syntax::symbol};
// Represent the original extent as a half-open byte range.
use std::ops::Range;

/// A nonempty logical line. Its first line establishes indentation for the
/// parser, even when a bracketed literal continues onto later lines.
pub(crate) struct Line {
    /// Leading space count on the first physical line.
    pub indent: usize,
    /// Original byte range from the first nonindent byte to one byte past the content.
    pub span: Range<usize>,
    /// Owned comment-free text with each list continuation joined by one space.
    pub text: String,
}

/// Scan one source buffer into nonempty logical lines. A bracketed value stays
/// in one line regardless of comment placement or physical indentation.
///
/// # Parameters
/// - `source`: Original UTF-8 document. All byte ranges refer to this buffer.
///
/// # Returns
/// Ordered nonempty lines with original byte ranges and space-based indentation.
///
/// # Errors
/// Reports tabs in indentation or an unmatched square bracket.
pub(crate) fn lex(source: &str) -> Result<Vec<Line>, Diagnostic> {
    // Only lines with content can introduce a parser item.
    let mut lines: Vec<Line> = Vec::new();
    // Count bytes through all physical lines, even those discarded as trivia.
    let mut offset = 0;
    // A positive count keeps subsequent lines in the current list.
    let mut brackets = 0_usize;
    let mut parentheses = 0_usize;
    // Retain each newline in the physical slice so byte accounting includes it.
    for raw in source.split_inclusive(symbol::NEWLINE) {
        // Anchor the current line before advancing to the next one.
        let start = offset;
        // Include CRLF, comments, and any other bytes removed below.
        offset += raw.len();
        // Leave leading spaces available for indentation measurement.
        let content = raw
            // The scanner treats the comment marker as the end of authored content.
            .split(symbol::COMMENT)
            // Select the content before the first marker.
            .next()
            // Use empty content when there is no segment.
            .unwrap_or_default()
            // Exclude line endings and trailing spaces from the content span.
            .trim_end();
        // Empty physical lines never start or terminate a parser block.
        if content.is_empty() {
            // The offset has already advanced, so later diagnostics retain their location.
            continue;
        }
        // Keep tabs visible here so they can be diagnosed outside a list.
        let head = content.trim_start_matches(symbol::SPACE);
        // A space occupies one byte, making the length difference the indentation width.
        let indent = content.len() - head.len();
        // Inside a list, continuation indentation does not participate in the block layout.
        if head.starts_with(symbol::TAB) && brackets == 0 {
            // Stop before the offending line can enter the parser with an ambiguous width.
            return Err(Diagnostic::new(
                // Use the same category as the parser's indentation checks.
                "INVALID_INDENT",
                // Label only the first tab after any initial spaces.
                start + indent..start + indent + 1,
                // Tell the author how to normalize the line.
                "use spaces for indentation",
            ));
        }
        // Retain the original content range separately from the text stored in the tree.
        let span = start + indent..start + content.len();
        // An indented operator continues the previous expression, never a block header.
        let continued = lines.last().is_some_and(|line| {
            let operators = ['+', '-', '*', '/'];
            indent > line.indent
                && !line.text.ends_with(':')
                && (head.starts_with(operators) || line.text.ends_with(operators))
        });
        if brackets == 0 && parentheses == 0 && !continued {
            // Publish the line before scanning brackets so later lines can extend it.
            lines.push(Line {
                // Let the parser compare the line with its enclosing block.
                indent,
                // Keep the same range available for bracket diagnostics below.
                span: span.clone(),
                // Own the content so later physical lines may be appended.
                text: head.into(),
            });
        // A continuation extends the most recent logical line.
        } else if let Some(line) = lines.last_mut() {
            // Keep one separator so adjoining atoms cannot become a different token.
            line.text.push(symbol::SPACE);
            // Continuation whitespace is layout, so preserve only the content.
            line.text.push_str(head.trim_start());
            // Extend the span through the last authored byte of this continuation.
            line.span.end = span.end;
        }
        // Track only structural brackets here. Their element grammar belongs to lowering.
        for (index, ch) in head.char_indices() {
            // Use byte indices so a marker after multibyte content still points at its own byte.
            match ch {
                // Each opener requires its own closer before indentation resumes.
                symbol::OPEN_BRACKET => brackets += 1,
                symbol::OPEN_PAREN => parentheses += 1,
                symbol::CLOSE_PAREN => parentheses = parentheses.saturating_sub(1),
                // A closer without an opener would underflow the bracket depth.
                symbol::CLOSE_BRACKET if brackets == 0 => {
                    // Translate the relative byte index to the original source.
                    let byte = span.start + index;
                    // Reject the unexpected delimiter at its exact location.
                    return Err(Diagnostic::new(
                        // Group both unfinished and unexpected brackets under one category.
                        "UNMATCHED_BRACKET",
                        // The closing bracket is one ASCII byte.
                        byte..byte + 1,
                        // Distinguish the extra delimiter from an unfinished list.
                        "unexpected closing bracket",
                    ));
                }
                // Account for a matched closer before deciding whether the next line continues.
                symbol::CLOSE_BRACKET => brackets -= 1,
                // All other characters are interpreted in the next passes.
                _ => {}
            }
        }
    }
    if parentheses != 0 {
        return Err(Diagnostic::new(
            "INVALID_EXPRESSION",
            source.len()..source.len(),
            "expected a closing parenthesis",
        ));
    }
    // An unfinished list cannot produce a complete model value.
    if brackets != 0 {
        // Point at the insertion site even when the last physical line is empty.
        return Err(Diagnostic::new(
            // Keep the category stable across bracket-related errors.
            "UNMATCHED_BRACKET",
            // EOF is a zero-length span, suitable for incomplete editor input.
            source.len()..source.len(),
            // Explain which delimiter would finish the list.
            "expected a closing bracket",
        ));
    }
    // Only complete logical lines reach the indentation parser.
    Ok(lines)
}
