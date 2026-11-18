//! Build a nested tree from indentation and delimiters.
//!
//! Keep layout errors here and model compatibility checks in lowering. The
//! parser can preserve a well-formed block even when the engine cannot execute
//! it, which lets the next pass point at the unsupported declaration.

// Consume normalized lines and carry their original source locations into tree items.
use crate::{
    Diagnostic,
    ast::{Body, Node},
    lexer::{Line, lex},
    syntax::symbol,
};
// Look ahead at indentation without consuming a sibling or an ancestor's next item.
use std::{iter::Peekable, vec::IntoIter};

/// Maximum depth at which a call can encounter a block before it must reject
/// further recursion. The root call starts at depth zero.
const MAX_BLOCK_DEPTH: usize = 32;

/// Read a standalone headerless document using the current layout contract.
/// Lowering constructs the shared model from the resulting tree.
///
/// # Parameters
/// - `source`: A complete or partially authored UTF-8 document.
///
/// # Returns
/// Top-level nodes ordered as authored.
///
/// # Errors
/// Reports the first layout or statement error.
pub(crate) fn parse(source: &str) -> Result<Vec<Node>, Diagnostic> {
    // Normalize physical lines first so bracket continuations never enter layout parsing.
    let mut lines = lex(source)?.into_iter().peekable();
    // The root is unindented and has no ancestor blocks.
    block(&mut lines, 0, 0)
}

/// Consume a block until dedenting to an ancestor. Each level establishes its
/// own sibling indentation so the lexer does not need to guess the indent width.
///
/// # Parameters
/// - `lines`: Remaining logical lines. Peek past the current block without consuming
///   any dedented line. On error, the caller discards the partial parse.
/// - `indent`: Required space count at this level.
/// - `depth`: Number of ancestor blocks.
///
/// # Returns
/// The siblings owned by this level, leaving the dedent for the caller.
///
/// # Errors
/// Reports orphan indentation, empty blocks, empty properties, or excessive nesting.
fn block(
    lines: &mut Peekable<IntoIter<Line>>,
    indent: usize,
    depth: usize,
) -> Result<Vec<Node>, Diagnostic> {
    // Preserve declaration order for lowering and its ordered population and rule lists.
    let mut nodes = Vec::new();
    // Leave a dedented line in the iterator for the appropriate ancestor.
    while let Some(line) = lines.next_if(|line| line.indent >= indent) {
        // Indenting after an ordinary statement cannot introduce an implicit child block.
        if line.indent != indent {
            // Report the current item where its indentation first becomes invalid.
            return Err(Diagnostic::new(
                // Share the indentation category with invalid tab diagnostics.
                "INVALID_INDENT",
                // The logical item retains the extent of the offending source.
                line.span,
                // Explain the relationship to the surrounding siblings.
                "indentation must match the current block",
            ));
        }
        // Check the trailing colon first because region headers can also contain an assignment.
        if let Some(header) = line.text.strip_suffix(symbol::BLOCK_START) {
            // Establish the child indent from its first line and require a nonempty body.
            let child_indent = lines
                // Retain this line for the recursive call.
                .peek()
                // Equal or lesser indentation means the block has no children.
                .filter(|child| child.indent > indent)
                // The first child sets the indentation for all of its siblings.
                .map(|child| child.indent)
                // An absent child is a source error at the block header.
                .ok_or_else(|| {
                    // Label the declaration that needs an indented body.
                    Diagnostic::new(
                        // Distinguish a missing body from unexpected sibling indentation.
                        "EMPTY_BLOCK",
                        // The header may still be needed if this check succeeds.
                        line.span.clone(),
                        // Give the author the next syntactic step.
                        "expected an indented body",
                    )
                })?;
            // Reject missing names and cap recursion before constructing a child tree.
            if depth == MAX_BLOCK_DEPTH || header.trim().is_empty() {
                // A malformed header cannot become an ordinary statement.
                return Err(Diagnostic::new(
                    // Both failures invalidate the block as a whole.
                    "INVALID_BLOCK",
                    // Point at the header that introduced the invalid scope.
                    line.span,
                    // Describe the name and nesting requirements together.
                    "expected a block name within the supported nesting depth",
                ));
            }
            // Append the block only after its children parse successfully.
            nodes.push(Node {
                // Keep the header range separate from the child ranges.
                span: line.span,
                // Ignore spacing before the colon while preserving the authored header words.
                head: header.trim_end().into(),
                // Consume only this block's children and preserve the dedent for this call.
                body: Body::Block(block(lines, child_indent, depth + 1)?),
            });
        // Split once so lowering can interpret the entire right-hand value.
        } else if let Some((raw_key, rest)) = line.text.split_once(symbol::ASSIGN) {
            // Whitespace around a key is layout and cannot change its identity.
            let key = raw_key.trim();
            // Exclude padding after the delimiter from the eventual value span.
            let value = rest.trim_start();
            // The delimiter and leading value whitespace are on the first physical line.
            let value_start = line.span.start + line.text.len() - value.len();
            // An assignment needs both sides before lowering can interpret it.
            if key.is_empty() || value.is_empty() {
                // Use the full statement range when one side has no bytes to label.
                return Err(Diagnostic::new(
                    // Keep an incomplete assignment distinct from a unit mismatch.
                    "INVALID_PROPERTY",
                    // Highlight the authored property, including its delimiter.
                    line.span,
                    // Identify the required syntax on either side of the delimiter.
                    "expected a property name and value",
                ));
            }
            // Store the assignment with both a value-specific and a declaration-wide location.
            nodes.push(Node {
                // The end comes from the original span even when a value continued across lines.
                body: Body::Value(value.into(), value_start..line.span.end),
                // Lowering identifies the property using the trimmed key.
                head: key.into(),
                // Retain the full line for property names and duplicate diagnostics.
                span: line.span,
            });
        } else {
            // Preserve bare statements for lowering to interpret in their enclosing section.
            nodes.push(Node {
                // Bare statements have no separate key or value.
                head: line.text,
                // Context-sensitive checks can still point to their original line.
                span: line.span,
                // Distinguish them from incomplete or empty assignments.
                body: Body::Statement,
            });
        }
    }
    // Hand this level's siblings back in order, with any dedent still pending.
    Ok(nodes)
}
