//! Reserved for the syntax tree between parsing and model lowering.
//!
//! Retain declaration order and the source spans of names, references, values,
//! and unit tokens. Lowering will need these spans to label the authored value
//! when a declaration cannot be mapped into the shared model.
