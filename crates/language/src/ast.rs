//! Carry source structure from indentation parsing to typed model lowering.
//!
//! The tree owns normalized logical text and retains separate byte ranges into
//! the authored buffer. This lets later passes work across physical lines
//! while presenting diagnostics against the file the author can edit.

// Use Rust's half-open range convention so every span can index the original UTF-8 buffer.
use std::ops::Range;

/// One ordered source item. The parser records its shape and wording.
/// Lowering checks whether that form is allowed by the enclosing declaration.
#[derive(Clone)]
pub(crate) struct Node {
    /// Original logical line in bytes. This omits initial indentation and can span physical lines.
    pub span: Range<usize>,
    /// Header without the colon, property key without the assignment, or entire bare statement.
    pub head: String,
    /// Body form selected by the source delimiter.
    pub body: Body,
}

/// Keep structural source forms distinct so a block cannot be consumed as a
/// property. The variant preserves structure before semantic checking.
#[derive(Clone)]
pub(crate) enum Body {
    /// The first field owns the normalized right-hand text. The second locates
    /// the original right-hand value as a half-open UTF-8 byte range.
    Value(String, Range<usize>),
    /// Children at the next indentation level, ordered as written.
    Block(Vec<Node>),
    /// A line whose statement text is stored entirely in the node's head.
    Statement,
}
