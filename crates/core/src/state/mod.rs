//! Persistent simulation state. A world publishes cells and fields at one completed step.

/// Share cell geometry, ordered storage, and seeded sampling inside the engine.
pub(crate) mod agent;
// Keep seeding and ownership of population rules together.
mod colony;
// Keep the completed-step index alongside the cells and fields it timestamps.
mod world;

/// Expose a live cell for observing identity, geometry, and state.
pub use agent::Cell;
/// Expose the owner used when the caller manages field slots.
pub use colony::Colony;
/// Expose the owner used when the simulation manages cells and fields together.
pub use world::World;
