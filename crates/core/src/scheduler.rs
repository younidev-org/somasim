//! Ordered simulation phases for the deterministic world transition.
//!
//! Local interactions and field responses observe the start of the step.
//! Lifecycle changes and contact then update the colony, and the field advance
//! prepares concentrations for the next step. The runtime samples the completed state.

// Bring the state, rules, and physical operations together at the phase boundary.
use super::{
    // Commit fates against the original cell slots.
    Cell,
    // Enforce the same live-cell ceiling as seeding.
    MAX_CELLS,
    // Advance only the grids that occupy active field slots.
    ScalarField,
    // Carry the resolved force settings without parsing model data here.
    SphericalMechanics,
    // Stage biological decisions before exchange or removal.
    behavior::{ActiveEffects, CellState, Rules, killed_cells, observe_fates},
    // Constrain full spheres and resolve overlap after lifecycle commits.
    environment::mechanics::{confine, integrate_forces, relax_contacts},
    // Reuse ordered agent storage and shared geometry for motion and birth.
    state::agent::{Agents, sample_ball, sample_direction, sphere_volume},
};
// Report invalid field references or capacity before publishing a new state.
use anyhow::{Result, ensure};
// Apply movement and division offsets in physical coordinates.
use nalgebra::Vector3;
// Stage and commit draws through the same run-local random stream.
use rand::rngs::SmallRng;
// Measure elapsed phase time independently of simulated time.
use std::time::{Duration, Instant};

/// Identifies completed work reported by the scheduler in execution order.
#[derive(Clone, Copy, Debug)]
pub enum StepPhase {
    /// Check field references before observing or mutating state.
    Validation,
    /// Evaluate local attacks against starting positions.
    LocalInteractions,
    /// Evaluate cell fate against starting fields.
    FieldSensing,
    /// Check the projected live-cell limit.
    CapacityCheck,
    /// Apply field exchange, arrest, and removals.
    ExchangeAndRemoval,
    /// Apply active movement, growth, and births.
    MovementGrowthDivision,
    /// Confine cells and run the selected contact solver.
    Mechanics,
    /// Advance sources and transport for an active field, identified by declaration slot.
    FieldAdvance(usize),
}

/// Advance the supplied agents and fields through one ordered transition. Validate field slots
/// and projected capacity before committing state or randomness, so the caller can retain its
/// last completed state on rejection.
///
/// # Parameters
/// - `agents`: Mutable live-cell storage and next agent ID.
/// - `rules`: Fixed rules indexed by population ID.
/// - `fields`: Mutable field slots in declaration order, including inactive slots.
/// - `bounds_um`: Inclusive lower and upper coordinates shared by the three axes, in µm.
/// - `mechanics`: Resolved force settings, or positional relaxation when absent.
/// - `rng`: Committed random stream for this run.
/// - `observe`: Receives each completed phase and its elapsed wall time.
///
/// # Returns
/// Success after all phases have committed. Units and ordering come from the resolved inputs.
///
/// # Errors
/// Returns an error if a required field is missing or inactive, or if projected live count
/// exceeds the limit. Rejection leaves agents, fields, and the committed RNG unchanged.
pub(super) fn step(
    agents: &mut Agents,
    rules: &[Rules],
    fields: &mut [Option<ScalarField>],
    bounds_um: [f64; 2],
    mechanics: Option<SphericalMechanics>,
    rng: &mut SmallRng,
    observe: &mut dyn FnMut(StepPhase, Duration),
) -> Result<()> {
    // Start with validation so rejected steps cannot publish successful mutation timings.
    let mut started = Instant::now();
    // Validate all rule references before any stochastic or mutable phase starts.
    ensure!(
        // Read the configured population rules, including those without live cells.
        rules
            // Walk rule sets in their resolved declaration order.
            .iter()
            // Include both exchange and gradient observations in field dependency checks.
            .all(|rule| rule
                .field_rules
                .iter()
                .map(|rule| rule.exchange.field.0)
                .chain(rule.chemotaxis.map(|rule| rule.field_index))
                // Require each slot to exist and contain an active grid.
                .all(|slot| fields.get(slot).is_some_and(Option::is_some))),
        // Report the unresolved dependency before any state changes.
        "cell rule references an unavailable scalar field"
    );
    // Report completed validation before starting interaction timing.
    observe(StepPhase::Validation, started.elapsed());
    // Exclude observer overhead from the next phase.
    started = Instant::now();
    // Stage random draws so capacity rejection preserves the next draw.
    let mut trial_rng = rng.clone();
    // Stage local deaths against starting positions.
    let killed = killed_cells(&agents.cells, rules, &mut trial_rng);
    // Record interaction work, including trial RNG setup.
    observe(StepPhase::LocalInteractions, started.elapsed());
    // Time fate sensing separately from contact-based attacks.
    started = Instant::now();
    // Read pre-exchange concentrations before any cell can alter another cell’s observation.
    let states = observe_fates(&agents.cells, rules, fields, &killed);
    // Close the read-only field observation phase.
    observe(StepPhase::FieldSensing, started.elapsed());
    // Measure effect staging together with capacity projection.
    started = Instant::now();
    // Stage active effects by original slot so deaths and arrest suppress division.
    let max_volume = sphere_volume(bounds_um[1] - bounds_um[0]);
    // Keep the starting slots until exchange and removal have committed.
    let effects: Vec<_> = agents
        .cells
        .iter()
        .enumerate()
        .map(|(index, cell)| {
            // A skipped fate pass preserves any existing arrest flag.
            let active = states
                .get(index)
                .map_or(!cell.arrested, |state| *state == CellState::Growing);
            // Dead and arrested cells emit no active effects and consume no draws.
            active.then(|| rules[cell.population.index()].active_effects(cell, fields, max_volume))
        })
        .collect();
    // Count the same staged divisions that will be committed.
    check_capacity(agents.cells.len(), &states, &effects)?;
    // Report capacity only when it passes.
    observe(StepPhase::CapacityCheck, started.elapsed());
    // Begin timing the lifecycle commit.
    started = Instant::now();
    // Both fallible checks precede this commit. A rejected step needs no state rollback.
    *rng = trial_rng;
    // Commit exchange and deaths while positions still match the observation phase.
    apply_cell_states(agents, rules, states, fields);
    // Attribute exchange and deaths to the same commit.
    observe(StepPhase::ExchangeAndRemoval, started.elapsed());
    // Time the active behaviors before mechanics.
    started = Instant::now();
    // Update active survivors and append staged daughters before resolving geometry.
    move_grow_and_divide(agents, effects.into_iter().flatten(), bounds_um, rng);
    // Close the growth phase after all births are visible.
    observe(StepPhase::MovementGrowthDivision, started.elapsed());
    // Include wall handling in the mechanics measurement.
    started = Instant::now();
    // Include arrested cells and newborns in the wall pass.
    for cell in &mut agents.cells {
        // Account for the latest radius, which growth or division can change.
        confine(cell, bounds_um);
    }
    // Use the confined, post-division geometry for contact.
    if let Some(settings) = mechanics {
        // Evaluate forces on one snapshot and apply the bounded displacement separately.
        integrate_forces(&mut agents.cells, bounds_um, settings, rng);
    } else {
        // Preserve the legacy positional trajectory for existing models.
        relax_contacts(&mut agents.cells, bounds_um, rng);
    }
    // Close mechanics before measuring the individual grids.
    observe(StepPhase::Mechanics, started.elapsed());
    // Preserve declaration indices when skipping inactive slots.
    for (slot, field) in fields.iter_mut().enumerate() {
        // Inactive fields perform no transport work.
        if let Some(field) = field {
            // Start timing only this field's advance.
            let started = Instant::now();
            // Transport post-exchange concentrations for the next observation phase.
            field.advance();
            // Identify the grid by its stable slot so the runtime can label it.
            observe(StepPhase::FieldAdvance(slot), started.elapsed());
        }
    }
    // Let the world publish a new step index only after every phase completes.
    Ok(())
}

/// Check that the committed generation will fit before applying any staged effects.
///
/// # Parameters
/// - `existing`: Starting live count.
/// - `states`: Starting-slot fates, empty when sensing can be skipped.
/// - `effects`: Active proposals by starting slot, with at most one birth per cell.
///
/// # Returns
/// Success when the projected live count fits the engine capacity.
///
/// # Errors
/// Returns an error when surviving cells and staged births would exceed capacity.
fn check_capacity(
    existing: usize,
    states: &[CellState],
    effects: &[Option<ActiveEffects>],
) -> Result<()> {
    // Below this bound even a birth from every starting cell fits.
    if existing > MAX_CELLS / 2 {
        // Both kinds of death free space before births.
        let deaths = states
            .iter()
            .filter(|state| matches!(state, CellState::Dead | CellState::Killed))
            .count();
        // Count the same proposals that will reserve IDs during commit.
        let births = effects
            .iter()
            .flatten()
            .filter(|effect| effect.divide)
            .count();
        // Reject before writing cells, fields, or the random stream.
        ensure!(
            existing - deaths + births <= MAX_CELLS,
            "division would exceed the Rust backend limit of {MAX_CELLS} live cells"
        );
    }
    // Permit the commit once the upper bound or exact count passes.
    Ok(())
}

/// Commit staged fates in original cell order after observations finish. Keep survivors in
/// order for reproducible draws and apply field exchange before field deaths are removed,
/// while interaction victims leave before exchange.
///
/// # Parameters
/// - `agents`: Mutable starting storage whose live-ID lookup follows compaction.
/// - `rules`: Resolved field exchange rules indexed by population ID.
/// - `states`: One staged fate per starting cell, or an empty vector to skip this pass.
/// - `fields`: Mutable field slots with every referenced grid present and active.
///
/// # Returns
/// Updates the fields and surviving cells in place, including their live-ID lookup.
fn apply_cell_states(
    agents: &mut Agents,
    rules: &[Rules],
    states: Vec<CellState>,
    fields: &mut [Option<ScalarField>],
) {
    // An empty fate list represents a skipped observation pass.
    if !states.is_empty() {
        // Consume fates in the same order that retain visits the original cells.
        let mut states = states.into_iter();
        // Commit removals and refresh the lookup without reordering survivors.
        agents.retain(|cell| {
            // Rely on one staged fate for each original slot.
            let state = states.next().expect("one state per existing cell");
            // An interaction victim is removed before it can exchange.
            if state == CellState::Killed {
                // Exclude this cell from all later phases.
                return false;
            }
            // Apply only the exchange rules declared by the cell’s population.
            for behavior in &rules[cell.population.index()].field_rules {
                // Apply the resolved write in declaration order at the starting position.
                let effect = behavior.exchange;
                // Resolve the target grid through its declaration slot.
                let field = fields[effect.field.0]
                    // Acquire mutable access only now that every observation is complete.
                    .as_mut()
                    // Rely on field-slot validation at step entry.
                    .expect("available scalar field");
                // Apply the exchange before moving the cell or removing a field death.
                field.exchange(
                    // Use the same starting position that was used for sensing.
                    cell.position_um,
                    // Limit uptake by the concentration available at the node.
                    effect.uptake,
                    // Deposit the resolved amount as a concentration increment.
                    effect.secretion,
                );
            }
            // Update the persistent flag so a cell can recover if conditions improve.
            cell.arrested = state == CellState::Arrested;
            // Remove field deaths after their final exchange.
            state != CellState::Dead
        });
    }
}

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
fn move_grow_and_divide(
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
        // Commit the volume that capacity projection used.
        cell.volume_um3 = effect.volume_um3;
        // Allocate a daughter only when the staged threshold decision requests it.
        if effect.divide {
            // Preserve the post-movement center as the reference point for both offsets.
            let center = Vector3::from(cell.position_um);
            // Explicit events use BioDynaMo's ratio-weighted placement.
            let (position_um, daughter_volume) = if let Some(rule) = effect.division {
                // Use the fixed axis when supplied, otherwise draw a seeded unit vector.
                let direction = rule
                    .axis
                    .map_or_else(|| sample_direction(rng), Vector3::from);
                // BioDynaMo uses the pre-division radius to scale the separation.
                let separation = cell.diameter_um() / 8.0;
                // Convert the ratio to separate volume shares without subtracting nearly equal values.
                let parent_fraction = 1.0 / (1.0 + rule.daughter_to_parent_ratio);
                // Use the product to preserve the smaller share for very small ratios.
                let daughter_fraction = parent_fraction * rule.daughter_to_parent_ratio;
                // Shift the retained parent by the daughter's share of the separation.
                cell.position_um = (center - direction * (separation * daughter_fraction)).into();
                // Preserve total volume by giving the larger share the residual.
                let total = cell.volume_um3;
                // Use the smaller share directly to avoid cancellation.
                let daughter_volume = if parent_fraction < daughter_fraction {
                    // Retain the smaller parent share before taking the residual.
                    cell.volume_um3 = total * parent_fraction;
                    // Give the daughter the remaining volume.
                    total - cell.volume_um3
                } else {
                    // Compute the smaller daughter share directly.
                    let daughter = total * daughter_fraction;
                    // Give the parent the remaining volume.
                    cell.volume_um3 = total - daughter;
                    // Carry the daughter share to the birth commit.
                    daughter
                };
                // Shift the daughter by the parent's share of the separation.
                (
                    (center + direction * (separation * parent_fraction)).into(),
                    daughter_volume,
                )
            } else {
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
            };
            // Stage the newborn outside the current traversal.
            daughters.push(Cell {
                // Assign a fresh identity even if an earlier death freed a slot.
                id: agents.next_id,
                // Carry the proposed center into the wall and contact phases.
                position_um,
                // Inherit the same population and therefore its rules.
                population: cell.population,
                // Defer the daughter’s first fate observation until the following step.
                arrested: false,
                // Commit the volume assigned by the selected division policy.
                volume_um3: daughter_volume,
            });
            // Reserve the next unique ID for any later birth.
            agents.next_id += 1;
        }
    }
    // Append and index births in parent order before the contact phase begins.
    agents.append(daughters);
}
