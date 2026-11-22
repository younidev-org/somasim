//! Commit movement, growth, and division for active survivors.
//!
//! Traverse survivors in storage order and apply the matching staged effects. Draw random
//! movement only when enabled and draw a division axis only when a birth requires one. The
//! retained parent keeps its ID. The newborn receives a fresh ID and the same population
//! slot, then enters storage after the parent traversal.
//!
//! Keeping these writes together preserves draw assignment and prevents daughters from
//! taking biological actions on their birth step. Equal and explicit division policies each
//! determine the volumes and initial centers. The resulting cells proceed to confinement and
//! contact, which can further move their centers.

// Apply staged effects while sharing geometry, sampling, and stable storage.
use crate::{
    Cell, DivisionRule,
    behavior::ActiveEffects,
    math::{sample_ball, sample_direction},
    state::agent::Agents,
};
// Compose physical motion and division offsets in three dimensions.
use nalgebra::Vector3;
// Preserve assignment of committed draws to survivors and births.
use rand::rngs::SmallRng;

/// BioDynaMo's explicit division separation is one eighth of the original diameter.
const DIVISION_SEPARATION_DIAMETER_DIVISOR: f64 = 8.0;

/// Advance active survivors using their resolved rules and allocate daughter IDs when growth
/// reaches the configured threshold. Append daughters after traversing the parents so they can
/// participate in contact this step and begin biological actions on the next one.
///
/// # Parameters
/// - `agents`: Mutable survivor storage and next available agent ID.
/// - `effects`: Staged proposals in the same order as active survivors.
/// - `bounds_um`: Lower and upper cubic bounds in µm.
/// - `rng`: Committed stream used for enabled movement and actual divisions.
///
/// # Returns
/// Mutates active survivors and appends and indexes newborns after parent traversal.
pub(super) fn move_grow_and_divide(
    agents: &mut Agents,
    mut effects: impl Iterator<Item = ActiveEffects>,
    bounds_um: [f64; 2],
    rng: &mut SmallRng,
) {
    // Daughters enter contact this step and run their first biological actions next step.
    let mut daughters = Vec::new();
    // Visit survivors in stable order to preserve random draw assignment.
    for cell in &mut agents.cells {
        // Arrest blocks active movement, growth, and division.
        if cell.arrested {
            // Leave the cell available for confinement and contact.
            continue;
        }
        // Stable compaction preserves the order of the corresponding proposals.
        let effect = effects.next().expect("one proposal per active survivor");
        // Apply movement before assigning the staged size.
        move_cell(cell, &effect, bounds_um, rng);
        // Use the same proposed volume and division decision as capacity projection.
        cell.volume_um3 = effect.volume_um3;
        // Only actual births consume a division draw and an ID.
        if effect.divide {
            // Stage the daughter for publication after all parents finish.
            daughters.push(divide(cell, agents.next_id, effect.division, rng));
            // Reserve the next fresh identity.
            agents.next_id += 1;
        }
    }
    // Make newborns visible to contact without visiting them in the parent loop.
    agents.append(daughters);
}

/// Commit the staged movement in the same random-then-directed order used by
/// the scheduler. Radius-aware confinement follows growth and division.
///
/// # Parameters
/// - `cell`: Active survivor to move.
/// - `effect`: Staged distances in µm.
/// - `bounds_um`: Cubic bounds in µm.
/// - `rng`: Run stream used when random motion is enabled.
///
/// # Returns
/// Updates the center in place.
pub(super) fn move_cell(
    cell: &mut Cell,
    effect: &ActiveEffects,
    bounds_um: [f64; 2],
    rng: &mut SmallRng,
) {
    // Consume a random movement sample only for enabled motion.
    if effect.movement_um > 0.0 || effect.directed_um != [0.0; 3] {
        // Use the same center bounds along all three axes.
        let [min, max] = bounds_um;
        // Scale the isotropic offset by the configured maximum distance.
        let mut position = Vector3::from(cell.position_um);
        // Preserve the random draw assignment and arithmetic of random-only motion.
        if effect.movement_um > 0.0 {
            // Random motion contributes at most its configured distance.
            position += sample_ball(rng) * effect.movement_um;
        }
        // Add directed motion to the same displacement before clamping to the domain.
        if effect.directed_um != [0.0; 3] {
            // The sum is bounded by the sum of the configured distances.
            position += Vector3::from(effect.directed_um);
        }
        // Clamp the center now and leave radius-aware confinement until size changes finish.
        cell.position_um = position.map(|coordinate| coordinate.clamp(min, max)).into();
    }
}

/// Split a parent and create its staged daughter before confinement or contact.
///
/// # Parameters
/// - `cell`: Retained parent at its staged predivision volume.
/// - `id`: Fresh daughter identity.
/// - `rule`: Optional explicit division policy.
/// - `rng`: Run stream used when the axis is sampled.
///
/// # Returns
/// Active daughter with the same population and its assigned volume and center.
pub(super) fn divide(
    cell: &mut Cell,
    id: u64,
    rule: Option<DivisionRule>,
    rng: &mut SmallRng,
) -> Cell {
    // Select placement from the configured policy while preserving its draw order.
    let (position_um, daughter_volume) = match rule {
        // Explicit events use the configured ratio and placement policy.
        Some(rule) => divide_asymmetric(cell, rule, rng),
        // Omitting the event preserves the symmetric baseline and its draw order.
        None => divide_equally(cell, rng),
    };
    // Stage the newborn outside the current traversal.
    Cell {
        // Assign a fresh identity even if an earlier death freed a slot.
        id,
        // Carry the proposed center into the wall and contact phases.
        position_um,
        // Inherit the same population and therefore its rules.
        population: cell.population,
        // Defer the daughter’s first fate observation until the following step.
        arrested: false,
        // Commit the volume assigned by the selected division policy.
        volume_um3: daughter_volume,
    }
}

/// Apply the seeded equal split used by the default policy.
///
/// # Parameters
/// - `cell`: Retained parent at its predivision size and center.
/// - `rng`: Run stream providing the division axis.
///
/// # Returns
/// New daughter center in µm and volume in µm³.
fn divide_equally(cell: &mut Cell, rng: &mut SmallRng) -> ([f64; 3], f64) {
    // Use the post-movement center as the origin for both offsets.
    let center = Vector3::from(cell.position_um);
    // Keep the existing seeded equal split and tangent placement for old models.
    let direction = sample_direction(rng);
    // Allocate equal volumes with the original arithmetic.
    cell.volume_um3 *= 0.5;
    // Preserve the original offset computation and roundoff.
    let offset = (direction * cell.diameter_um()) / 2.0;
    // Shift the parent opposite the sampled direction.
    cell.position_um = (center - offset).into();
    // Give the daughter the same volume at the opposite offset.
    ((center + offset).into(), cell.volume_um3)
}

/// Apply BioDynaMo's radius-scaled placement and a volume-conserving split.
///
/// # Parameters
/// - `cell`: Retained parent at its predivision size and center.
/// - `rule`: Resolved volume ratio and optional unit axis.
/// - `rng`: Run stream providing an axis when no fixed axis was supplied.
///
/// # Returns
/// New daughter center in µm and volume in µm³.
fn divide_asymmetric(cell: &mut Cell, rule: DivisionRule, rng: &mut SmallRng) -> ([f64; 3], f64) {
    // Use the post-movement center as the origin for both offsets.
    let center = Vector3::from(cell.position_um);
    // Use the fixed axis when supplied, otherwise draw a seeded unit vector.
    let direction = rule
        .axis
        .map_or_else(|| sample_direction(rng), Vector3::from);
    // BioDynaMo uses the pre-division radius to scale the separation.
    let separation = cell.diameter_um() / DIVISION_SEPARATION_DIAMETER_DIVISOR;
    // Convert the ratio to separate volume shares without subtracting nearly equal values.
    let parent_fraction = 1.0 / (1.0 + rule.daughter_to_parent_ratio);
    // Use the product to preserve the smaller share for very small ratios.
    let daughter_fraction = parent_fraction * rule.daughter_to_parent_ratio;
    // Shift the retained parent by the daughter's share of the separation.
    cell.position_um = (center - direction * (separation * daughter_fraction)).into();
    // Give the larger volume share the residual to avoid cancellation.
    let (parent_volume, daughter_volume) =
        division_volumes(cell.volume_um3, parent_fraction, daughter_fraction);
    // Keep the parent's allocated volume for subsequent contact.
    cell.volume_um3 = parent_volume;
    // Shift the daughter by the parent's share of the separation.
    (
        (center + direction * (separation * parent_fraction)).into(),
        daughter_volume,
    )
}

/// Compute the smaller share directly and assign the residual to the larger.
///
/// # Parameters
/// - `total`: Predivision volume in µm³.
/// - `parent_fraction`: Resolved dimensionless parent share.
/// - `daughter_fraction`: Resolved dimensionless daughter share.
///
/// # Returns
/// Parent and daughter volumes in µm³.
fn division_volumes(total: f64, parent_fraction: f64, daughter_fraction: f64) -> (f64, f64) {
    // Multiplication retains precision for the smaller share.
    if parent_fraction < daughter_fraction {
        // Keep the small parent volume and allocate the remainder to the daughter.
        let parent = total * parent_fraction;
        // Use subtraction for the large share so both volumes account for the original.
        (parent, total - parent)
    } else {
        // Keep the small daughter volume and allocate the remainder to the parent.
        let daughter = total * daughter_fraction;
        // Keep the same residual policy when the daughter is the smaller cell.
        (total - daughter, daughter)
    }
}
