//! Deterministic, single-threaded agent engine for spherical cells in a cubic domain.
//!
//! A [World] advances cells and scalar fields together. The scheduler decides when
//! rules observe or mutate that state. Model parsing, validation, and export live
//! outside the engine so each mechanism can be exercised with resolved inputs.

mod agent;
mod behavior;
mod colony;
mod field;
mod mechanics;
mod scheduler;
mod spatial;
mod world;

pub use agent::Cell;
pub use behavior::{FieldRule, InteractionRule, Population};
pub use colony::Colony;
pub use field::ScalarField;
pub use world::World;

/// Bound the number of live agents before creating any new cells.
pub const MAX_CELLS: usize = 65_536;
pub const VERSION: &str = concat!("somasim-core-", env!("CARGO_PKG_VERSION"));
