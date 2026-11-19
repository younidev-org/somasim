//! Read and save the portable Soma project container. The archive owns exactly
//! one model document, and the language and runtime interpret its contents.

mod library;
mod loader;
mod manifest;

/// Project container and its editable Soma source.
pub use loader::Project;

/// File extension routed to the project loader by the runtime.
pub const EXTENSION: &str = "somaproj";
