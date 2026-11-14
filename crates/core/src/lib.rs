//! Deterministic, single-threaded agent engine for spherical cells in a cubic domain.
//!
//! A [World] advances cells and scalar fields together. The scheduler decides when
//! rules observe or mutate that state. Model parsing, validation, and export live
//! outside the engine so each mechanism can be exercised with resolved inputs.

// Keep population rules and pre-commit decisions behind the crate API.
mod behavior;
// Keep spatial queries, contact, and field transport in the shared domain layer.
mod environment;
// Centralize phase order so every entry point advances the same transition.
mod scheduler;
// Group storage and ownership of the last completed simulation state.
mod state;

/// Expose the typed inputs needed to configure populations before constructing a world.
pub use behavior::{
    ChemotaxisRule, DivisionRule, FieldRule, InteractionRule, Population, PopulationId,
};
/// Expose concentration grids and the parameters for optional force integration.
pub use environment::{FieldBoundary, ScalarField, SphericalMechanics};
/// Expose the live cell view and the two owners used to advance simulations.
pub use state::{Cell, Colony, World};

/// Bound the number of live agents before creating any new cells.
pub const MAX_CELLS: usize = 65_536;
/// Identify the engine build in recorded runs so results can be traced to their version.
pub const VERSION: &str = concat!("somasim-core-", env!("CARGO_PKG_VERSION"));

/// Identify scheduler phases for elapsed-time reports.
pub use scheduler::StepPhase;
