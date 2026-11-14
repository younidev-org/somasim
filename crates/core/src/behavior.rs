//! Resolve shared population rules and propose effects from biological observations.
//!
//! Founder settings bind each population to immutable rules for motion, growth, division,
//! local interactions, and field response. Resolution converts parameters such as division
//! diameter to the units used during the step. Every cell and its descendants can then reuse
//! the same configuration through the population ID.
//!
//! Keep rule evaluation here because it determines what a cell proposes. The scheduler
//! decides which proposals survive fate and capacity checks and when they mutate the world.
//! Local interactions and field fates have dedicated modules because they observe different
//! inputs and have different consequences for commit.

// Public declarations and internal staged effects have separate owners.
mod active;
mod config;
mod fate;
mod interactions;
mod rules;

/// Expose typed population input declarations.
pub use config::{
    ChemotaxisRule, DivisionRule, FieldRule, InteractionRule, Population, PopulationId,
};
// Expose the scheduler-facing core contracts through the behavior module.
pub(super) use active::ActiveEffects;
pub(super) use fate::CellState;
pub(crate) use fate::observe_fates;
pub(crate) use interactions::killed_cells;
pub(super) use rules::Rules;
