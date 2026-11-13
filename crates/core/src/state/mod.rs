//! Persistent simulation state. A world publishes cells and fields at one completed step.

pub(crate) mod agent;
mod colony;
mod world;

pub use agent::Cell;
pub use colony::Colony;
pub use world::World;
