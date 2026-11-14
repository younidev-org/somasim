//! Stage local attack outcomes against the starting colony.
//!
//! Use the uniform spatial index to find candidates, then check the target population and
//! exact center distance before drawing an outcome. Stable traversal assigns draws
//! reproducibly. A target already marked for removal consumes no further attack draws.
//! Marked attackers can still act because the pass reads the same starting colony
//! throughout.
//!
//! Return marks by starting slot so the scheduler can combine them with field fates before
//! removing cells. Draw on the trial stream supplied by the scheduler so capacity rejection
//! can discard both the marks and their random draws.

// Read immutable attack rules by population slot.
use super::Rules;
// Combine candidate lookup with exact center distances.
use crate::{Cell, environment::spatial::SpatialGrid, math::displacement};
// Assign attack draws from the caller’s trial stream.
use rand::{RngExt, rngs::SmallRng};

/// Evaluate attacks against the starting colony and consume draws on the caller’s trial RNG.
/// Return marks indexed by original storage slot so all starting attackers can act before
/// removals change the array.
///
/// # Parameters
/// - `cells`: Live cells in their starting traversal order.
/// - `rules`: Resolved rules indexed by population ID.
/// - `rng`: Trial random stream advanced only for eligible attacks.
///
/// # Returns
/// A kill mask indexed by original cell slot, or an empty vector when no live attacker has
/// positive reach.
pub(crate) fn killed_cells(cells: &[Cell], rules: &[Rules], rng: &mut SmallRng) -> Vec<bool> {
    // Size the index for the largest attack currently present.
    let max_radius = cells
        // Consider only live cells at the start of this pass.
        .iter()
        // Ignore populations whose cells have no active attack rule.
        .filter_map(|cell| rules[cell.population.index()].interaction.as_ref())
        // Use center-to-center reach in micrometers.
        .map(|rule| rule.radius_um)
        // Use zero as the sentinel for a pass without positive attack reach.
        .fold(0.0, f64::max);
    // Skip the spatial index when there can be no eligible attacks.
    if max_radius <= 0.0 {
        // Signal that there is no per-slot kill mask to apply.
        return Vec::new();
    }
    // Index starting positions so every attacker observes the same geometry.
    let grid = SpatialGrid::new(cells.iter().map(|cell| cell.position_um), max_radius);
    // Keep removals staged by original slot until all attacks finish.
    let mut killed = vec![false; cells.len()];
    // Traverse live cells in storage order to preserve seeded draw assignment.
    for (i, attacker) in cells.iter().enumerate() {
        // Use the attacker’s population to select the shared rule.
        let Some(rule) = &rules[attacker.population.index()].interaction else {
            // A cell without a rule consumes no attack draw.
            continue;
        };
        // Compare squared distances to avoid a square root per candidate.
        let radius_squared = rule.radius_um * rule.radius_um;
        // Inspect nearby buckets before applying exact biological eligibility.
        for j in grid.candidates(i) {
            // Resolve the candidate through the same starting slice used to build the index.
            let target = &cells[j];
            // Skip marked targets so a successful attack ends draws for that target.
            // Prevent a cell from attacking itself even if its own population is eligible.
            if j != i
                // Avoid drawing for a target whose removal is already staged.
                && !killed[j]
                // Apply the configured target populations before computing the exact range.
                && rule.target_populations.contains(&target.population)
                // Exclude a target exactly on the cutoff.
                && displacement(attacker.position_um, target.position_um).norm_squared() < radius_squared
                // Consume randomness only after every deterministic eligibility test passes.
                && rng.random::<f64>() < rule.kill_probability
            {
                // Stage the victim without changing which attackers can still act.
                killed[j] = true;
            }
        }
    }
    // Return the original-slot mask to the scheduler.
    killed
}
