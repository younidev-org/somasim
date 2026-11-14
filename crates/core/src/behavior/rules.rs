//! Resolve immutable rules once per population.
//!
//! Convert the division threshold to volume and bind exchange to typed field
//! slots before stepping. Ordered rules keep field writes reproducible while
//! descendants share the same settings through their population slots.

// Lower the public population configuration into per-step engine settings.
use super::{ChemotaxisRule, DivisionRule, FieldRule, InteractionRule, Population};
// Match the conversion used for founder size and division.
use crate::math::sphere_volume;

/// Declaration-order address of a scalar grid in a resolved population.
#[derive(Clone, Copy)]
pub(crate) struct FieldId(
    /// Index into the world’s declaration-order field array.
    pub(crate) usize,
);

/// A field write requested at a cell’s starting center.
// Copy staged exchange quantities without copying the field grid.
#[derive(Clone, Copy)]
pub(crate) struct ExchangeEffect {
    /// Stable target slot in the world’s field array.
    pub(crate) field: FieldId,
    /// Requested removal in µM at the sampled node.
    pub(crate) uptake: f64,
    /// Addition in µM after uptake.
    pub(crate) secretion: f64,
}

/// A resolved field behavior couples one observation with its exchange proposal.
pub(crate) struct FieldBehavior {
    /// Ordered exchange emitted when the cell is eligible to write.
    pub(crate) exchange: ExchangeEffect,
    /// Thresholds evaluated against the pre-exchange field.
    pub(crate) response: FieldRule,
}

/// Owned parameters shared by all cells in a resolved population.
pub(crate) struct Rules {
    /// Maximum movement offset in µm for one active step.
    pub(crate) movement_um: f64,
    /// Growth increment in µm³ for one active step.
    pub(crate) growth_um3_per_step: f64,
    /// Optional division threshold in µm³, matching the unit used by growth.
    pub(crate) division_volume: Option<f64>,
    /// Optional division event settings shared by ancestors and descendants.
    pub(crate) division: Option<DivisionRule>,
    /// Optional directed movement shared across the population.
    pub(crate) chemotaxis: Option<ChemotaxisRule>,
    /// Resolved field rules retained in declaration order for exchange.
    pub(crate) field_rules: Vec<FieldBehavior>,
    /// Active attack rule, if its probability and target set permit an effect.
    pub(crate) interaction: Option<InteractionRule>,
}

// Resolve configuration once for every population.
impl Rules {
    /// Resolve the settings reused by all cells in one population. Convert the diameter
    /// threshold into volume once and drop inactive attacks so the scheduler can avoid
    /// unnecessary neighbor work.
    ///
    /// # Parameters
    /// - `population`: Validated founder settings and per-step rules for one declaration.
    ///
    /// # Returns
    /// Owned rules with the division threshold converted to µm³ and inactive attacks removed.
    pub(crate) fn from_population(population: &Population) -> Self {
        // Keep resolved values together for every cell in this population.
        Self {
            // Movement already arrives as a per-step distance in micrometers.
            movement_um: population.movement_um,
            // The runtime has already scaled growth by the time step.
            growth_um3_per_step: population.growth_um3_per_step,
            // Compare against the same volume used for growth and daughter allocation.
            division_volume: population.divide_at_um.map(sphere_volume),
            // Preserve the configured event policy across generations.
            division: population.division,
            // Resolve the gradient rule once for all live cells of this population.
            chemotaxis: population.chemotaxis,
            // Own the resolved field rules after the input declarations go out of scope.
            field_rules: population
                .field_rules
                // Retain declaration order for cells competing at the same node.
                .iter()
                // Resolve each grid address and keep its thresholds together.
                .map(|rule| FieldBehavior {
                    // Cache the typed target and per-step exchange for every cell sharing this rule.
                    exchange: ExchangeEffect {
                        // Keep the declaration slot stable even when unrelated fields are inactive.
                        field: FieldId(rule.field_index),
                        // Defer the availability clamp until ordered commit.
                        uptake: rule.consume_um_per_step,
                        // Keep secretion separate because earlier writes can feed later uptake.
                        secretion: rule.secrete_um_per_step,
                    },
                    // Copy the thresholds once during resolution.
                    response: *rule,
                })
                // Own the resolved exchanges for the lifetime of the colony.
                .collect(),
            // Retain only interactions that can change the world.
            interaction: population
                // An absent interaction means this population cannot attack.
                .interaction
                // Inspect the configuration without taking it from the model.
                .as_ref()
                // Avoid allocating neighbor work or consuming draws for disabled attacks.
                .filter(|rule| rule.kill_probability > 0.0 && !rule.target_populations.is_empty())
                // Own the active rule once per population.
                .cloned(),
        }
    }
}
