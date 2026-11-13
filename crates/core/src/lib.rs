//! Deterministic, single-threaded agent engine for spherical cells in a cubic domain.
//!
//! A [World] advances cells and scalar fields together. The scheduler decides when
//! rules observe or mutate that state. Model parsing, validation, and export live
//! outside the engine so each mechanism can be exercised with resolved inputs.

mod behavior;
mod environment;
mod scheduler;
mod state;

pub use behavior::{FieldRule, InteractionRule, Population, PopulationId};
pub use environment::ScalarField;
pub use state::{Cell, Colony, World};

/// Bound the number of live agents before creating any new cells.
pub const MAX_CELLS: usize = 65_536;
pub const VERSION: &str = concat!("somasim-core-", env!("CARGO_PKG_VERSION"));
