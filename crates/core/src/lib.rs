//! Run a seeded simulation of spherical cells in a cubic domain.
//!
//! The crate exposes typed starting conditions and completed-state views. [World] owns the
//! colony and field grids and publishes them together at one step index. The scheduler
//! controls when agents observe the world, when their effects are applied, and when physics
//! and transport run.
//!
//! Keeping this boundary at resolved numerical inputs lets the CLI, Studio, and isolated
//! tests exercise the same transition. File parsing, experiment supervision, and export
//! belong to the calling layers. Stable agent traversal and explicit random streams make
//! replay a property of the engine contract. Optional workers evaluate independent
//! numerical work while biological decisions and commits retain their traversal order.

// Keep population rules and pre-commit decisions behind the crate API.
mod behavior;
// Provide stable error identifiers to engine callers.
pub mod diagnostic;
// Share input bounds with the source validator.
pub mod limits;
// Keep spatial queries, contact, and field transport in the shared domain layer.
mod environment;
// Share geometry and random sampling across mechanisms.
mod math;
// Centralize phase order so every entry point advances the same transition.
mod scheduler;
// Group storage and ownership of the last completed simulation state.
mod state;

/// Expose the typed inputs needed to configure populations before constructing a world.
pub use behavior::{
    ChemotaxisRule, DivisionRule, FieldRule, InteractionRule, Population, PopulationId,
};
/// Expose concentration grids and the parameters for optional force integration.
pub use environment::{FieldBoundary, SNAPSHOT_CONTACT_VERSION, ScalarField, SphericalMechanics};
/// Expose the live cell view and the two owners used to advance simulations.
pub use state::{Cell, Colony, World};

/// Bound the number of live agents before creating any new cells.
pub const MAX_CELLS: usize = 250_000;
/// Identify the engine build in recorded runs so results can be traced to their version.
pub const VERSION: &str = concat!("somasim-core-", env!("CARGO_PKG_VERSION"));

/// Identify scheduler phases for elapsed-time reports.
pub use scheduler::StepPhase;
