//! Organize the state that persists between simulation steps.
//!
//! Agent storage holds live cells and stable identities. The colony adds population rules,
//! bounds, and the run's RNG. The world adds field grids and the completed-step index so
//! readers can sample consistent cells and fields.
//!
//! Separate owners let the same scheduler serve callers with their own field slots and
//! callers that use a complete world. The checked world constructor delegates input checks
//! to the validation module before seeding.

/// Share live cells and ordered storage inside the engine.
pub(crate) mod agent;
// Keep seeding and ownership of population rules together.
mod colony;
// Keep the completed-step index alongside the cells and fields it timestamps.
mod world;
// Keep resolved input checks separate from world ownership.
mod world_validation;

/// Expose a live cell for observing identity, geometry, and state.
pub use agent::Cell;
/// Expose the owner used when the caller manages field slots.
pub use colony::Colony;
/// Expose the owner used when the simulation manages cells and fields together.
pub use world::World;
