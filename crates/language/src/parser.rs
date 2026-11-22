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

/// Read a standalone document and recover at statement boundaries. Return a
/// usable tree only when every statement parsed successfully.
///
/// # Parameters
/// - `source`: A complete or partially authored UTF-8 document.
///
/// # Returns
/// Top-level nodes ordered as authored.
///
/// # Errors
/// Returns a lexical failure or the structural diagnostics found in source order.
pub(crate) fn parse(source: &str) -> Result<Vec<Node>, Vec<Diagnostic>> {
    // Bracket continuations are resolved before treating indentation as structure.
    let mut lines = lex(source)
        // A lexical failure has no logical line stream to recover from.
        .map_err(|diagnostic| vec![diagnostic])?
        // Own each line so successful statements can move their text into the tree.
        .into_iter()
        // Keep the next dedent available without consuming it.
        .peekable();
    // Keep errors separate from partial nodes so a rejected document cannot reach lowering.
    let mut diagnostics = Vec::new();
    // The root scope has no indentation or ancestors.
    let nodes = block(&mut lines, 0, 0, &mut diagnostics);
    // Publish nodes only when all structural checks passed.
    if diagnostics.is_empty() {
        // The full tree can proceed to typed lowering.
        Ok(nodes)
    } else {
        // Discard partial nodes to avoid spurious missing declarations and references.
        Err(diagnostics)
    }
}

/// Parse siblings at one indentation level. When a statement fails, discard
/// its unusable children and resume at a sibling or return to its ancestor.
///
/// # Parameters
/// - `lines`: Remaining input, including the next line at a dedent if present.
/// - `indent`: Space count required of siblings at this level.
/// - `depth`: Number of ancestor blocks.
/// - `diagnostics`: Source-ordered errors shared by all levels of this parse.
///
/// # Returns
/// Nodes from this level. The caller discards the tree if diagnostics were recorded.
fn block(
    lines: &mut Peekable<IntoIter<Line>>,
    indent: usize,
    depth: usize,
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<Node> {
    // Preserve source order for population and rule lowering.
    let mut nodes = Vec::new();
    // Always consume a statement before attempting it and leave dedents for ancestors.
    while let Some(line) = lines.next_if(|line| line.indent >= indent) {
        // Indenting after an ordinary statement cannot introduce an implicit block.
        let node = if line.indent != indent {
            // Record the first offending line of the orphaned scope.
            Err(Diagnostic::new(
                // Share the category with lexical indentation errors.
                "INVALID_INDENT",
                // Label the actual source that appeared where a sibling was expected.
                line.span,
                // Explain how to align this line with the current scope.
                "indentation must match the current block",
            ))
        } else {
            // Read the statement and any child scopes it legitimately introduces.
            statement(line, lines, depth, diagnostics)
        };
        // Decide whether this line can contribute a node or requires resynchronizing.
        match node {
            // Preserve each usable sibling for a structurally valid result.
            Ok(node) => nodes.push(node),
            // A failed statement gives no reliable scope for its indented descendants.
            Err(diagnostic) => {
                // Keep the primary failure instead of producing one error per child.
                diagnostics.push(diagnostic);
                // Consume only deeper lines. A sibling or ancestor remains untouched.
                while lines.next_if(|line| line.indent > indent).is_some() {}
            }
        }
    }
    // Hand back the siblings and leave any dedent pending in the iterator.
    nodes
}

/// Parse one already-aligned logical line. Check the colon before assignment
/// because region headers can contain both delimiters.
///
/// # Parameters
/// - `line`: Consumed statement whose indentation matches its block.
/// - `lines`: Remaining logical lines, used for any indented children.
/// - `depth`: Number of ancestor blocks, bounded before recursion.
/// - `diagnostics`: Shared accumulator for errors found within child scopes.
///
/// # Returns
/// The structural node, with child recovery handled by the nested block parser.
///
/// # Errors
/// Reports a malformed or empty block header or an incomplete assignment.
fn statement(
    line: Line,
    lines: &mut Peekable<IntoIter<Line>>,
    depth: usize,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<Node, Diagnostic> {
    // A trailing colon starts a new indentation scope.
    if let Some(header) = line.text.strip_suffix(symbol::BLOCK_START) {
        // Establish the child indent from its first line and require a nonempty body.
        let child_indent = lines
            // Retain this line for the recursive call.
            .peek()
            // Equal or lesser indentation means the block has no children.
            .filter(|child| child.indent > line.indent)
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
        // Visit child scopes now so their diagnostics retain source order.
        Ok(Node {
            // Keep the header range separate from the child ranges.
            span: line.span,
            // Ignore spacing before the colon while preserving the authored header words.
            head: header.trim_end().into(),
            // Consume only this block's children and preserve the dedent for this call.
            body: Body::Block(block(lines, child_indent, depth + 1, diagnostics)),
        })
    // Split at an assignment rather than an equals sign inside a comparison.
    // A bare measurement predicate needs to reach lowering as a statement.
    } else if let Some(index) = line
        .text
        .match_indices(symbol::ASSIGN)
        .find_map(|(index, _)| {
            // Examine the neighbors of this ASCII delimiter without slicing a character.
            let before = &line.text[..index];
            let after = &line.text[index + symbol::ASSIGN.len_utf8()..];
            // Equality, inequality, and ordered comparisons all keep the original statement shape.
            (!before.ends_with([symbol::ASSIGN, symbol::BANG, symbol::LESS, symbol::GREATER])
                && !after.starts_with(symbol::ASSIGN))
            .then_some(index)
        })
    {
        let (raw_key, assignment) = line.text.split_at(index);
        let rest = &assignment[symbol::ASSIGN.len_utf8()..];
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
        Ok(Node {
            // The end comes from the original span even when a value continued across lines.
            body: Body::Value(value.into(), value_start..line.span.end),
            // Lowering identifies the property using the trimmed key.
            head: key.into(),
            // Retain the full line for property names and duplicate diagnostics.
            span: line.span,
        })
    } else {
        // Preserve bare statements for lowering to interpret in their enclosing section.
        Ok(Node {
            // Bare statements have no separate key or value.
            head: line.text,
            // Context-sensitive checks can still point to their original line.
            span: line.span,
            // Distinguish them from incomplete or empty assignments.
            body: Body::Statement,
        })
    }
}
