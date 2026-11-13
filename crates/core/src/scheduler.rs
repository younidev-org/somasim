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
    behavior::{CellState, Rules, killed_cells, observe_fates},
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
/// - `agents` — Mutable live-cell storage and next agent ID.
/// - `rules` — Fixed rules indexed by population ID.
/// - `fields` — Mutable field slots in declaration order, including inactive slots.
/// - `bounds_um` — Inclusive lower and upper coordinates shared by the three axes, in µm.
/// - `mechanics` — Resolved force settings, or positional relaxation when absent.
/// - `rng` — Committed random stream for this run.
/// - `observe` — Receives each completed phase and its elapsed wall time.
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
            // Check every field dependency across the rule sets.
            .flat_map(|rule| &rule.field_rules)
            // Require the slot to exist and contain an active grid.
            .all(|rule| fields.get(rule.field_index).is_some_and(Option::is_some)),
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
    // Time the capacity projection before any commit.
    started = Instant::now();
    // Reject an oversized projected generation before committing the trial draws.
    check_capacity(&agents.cells, rules, &states)?;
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
    move_grow_and_divide(agents, rules, bounds_um, rng);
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

/// Project survivors and daughters from the planned fates before assigning IDs or changing
/// storage. Deaths free capacity in the same step, and populations at or below half the limit
/// can skip projection because each existing cell can produce at most one daughter.
///
/// # Parameters
/// - `cells` — Starting live cells used to predict the next generation.
/// - `rules` — Resolved per-population growth and division settings.
/// - `states` — Fates in starting-slot order, or an empty slice to use existing arrest flags.
///
/// # Returns
/// Success when predicted live count fits the engine capacity.
///
/// # Errors
/// Returns an error if the step would exceed the live-cell limit.
fn check_capacity(cells: &[Cell], rules: &[Rules], states: &[CellState]) -> Result<()> {
    // Count the original generation before any fates are committed.
    let existing = cells.len();
    // Below this bound, even one daughter per existing cell fits.
    if existing > MAX_CELLS / 2 {
        // Each existing cell can add at most one daughter, so only larger colonies need a projection.
        // Compute the exact population size for the potentially oversized case.
        let next_count = cells
            // Read each agent without modifying its state.
            .iter()
            // Use the starting slot to recover its staged fate.
            .enumerate()
            // Predict how many live cells this agent contributes.
            .map(|(i, cell)| {
                // Use the same growth and division inputs as the commit phase.
                let rule = &rules[cell.population.index()];
                // Fall back to the current arrest flag when no fate pass ran.
                let state = states.get(i).copied().unwrap_or(if cell.arrested {
                    // An already arrested cell still occupies one slot.
                    CellState::Arrested
                // An unmarked active cell can reach its division threshold.
                } else {
                    // Use the active projection for that cell.
                    CellState::Growing
                });
                // Count survivors and births according to the fate that will be committed.
                match state {
                    // Both kinds of death release one existing slot.
                    CellState::Dead | CellState::Killed => 0,
                    // Arrest preserves the cell and suppresses division.
                    CellState::Arrested => 1,
                    // Active cells survive and may add one daughter.
                    CellState::Growing => {
                        // Count the parent plus the threshold test converted to zero or one.
                        1 + usize::from(
                            // A missing division threshold cannot produce a daughter.
                            rule.division_volume
                                // Compare the same post-growth volume to the threshold as the commit phase.
                                .is_some_and(|limit| cell.volume_um3 + rule.per_step >= limit),
                        )
                    }
                }
            })
            // Total the predicted live cells across all original slots.
            .sum::<usize>();
        // Enforce the capacity before any ID or field mutation.
        ensure!(
            // Exact capacity is legal.
            next_count <= MAX_CELLS,
            // Report the configured ceiling so callers can revise the model.
            "division would exceed the Rust backend limit of {MAX_CELLS} live cells"
        );
    }
    // Allow commit after the bound or exact projection passes.
    Ok(())
}

/// Commit staged fates in original cell order after observations finish. Keep survivors in
/// order for reproducible draws and apply field exchange before field deaths are removed,
/// while interaction victims leave before exchange.
///
/// # Parameters
/// - `agents` — Mutable starting storage whose live-ID lookup follows compaction.
/// - `rules` — Resolved field exchange rules indexed by population ID.
/// - `states` — One staged fate per starting cell, or an empty vector to skip this pass.
/// - `fields` — Mutable field slots with every referenced grid present and active.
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
            for rule in &rules[cell.population.index()].field_rules {
                // Resolve the target grid through its declaration slot.
                let field = fields[rule.field_index]
                    // Acquire mutable access only now that every observation is complete.
                    .as_mut()
                    // Rely on field-slot validation at step entry.
                    .expect("available scalar field");
                // Apply the exchange before moving the cell or removing a field death.
                field.exchange(
                    // Use the same starting position that was used for sensing.
                    cell.position_um,
                    // Limit uptake by the concentration available at the node.
                    rule.consume_um_per_step,
                    // Deposit the resolved amount as a concentration increment.
                    rule.secrete_um_per_step,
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
/// - `agents` — Mutable survivor storage and next available agent ID.
/// - `rules` — Resolved movement, growth, and division parameters indexed by population ID.
/// - `bounds_um` — Lower and upper cubic bounds in µm.
/// - `rng` — Committed stream used for enabled movement and actual divisions.
///
/// # Returns
/// Mutates active survivors and appends and indexes newborns after parent traversal.
fn move_grow_and_divide(
    agents: &mut Agents,
    rules: &[Rules],
    bounds_um: [f64; 2],
    rng: &mut SmallRng,
) {
    // Cap non-dividing growth at the largest sphere the cube can contain.
    let max_volume = sphere_volume(bounds_um[1] - bounds_um[0]);
    // Daughters enter contact this step and run their first biological actions next step.
    let mut daughters = Vec::new();
    // Visit survivors in stable order to preserve random draw assignment.
    for cell in &mut agents.cells {
        // Arrest blocks active movement, growth, and division.
        if cell.arrested {
            // Leave the cell available for confinement and contact.
            continue;
        }
        // Resolve the shared per-step settings by population.
        let rule = &rules[cell.population.index()];
        // Consume a random movement sample only for enabled motion.
        if rule.movement_um > 0.0 {
            // Use the same center bounds along all three axes.
            let [min, max] = bounds_um;
            // Scale the isotropic offset by the configured maximum distance.
            let position = Vector3::from(cell.position_um) + sample_ball(rng) * rule.movement_um;
            // Clamp the center now and leave radius-aware confinement until size changes finish.
            cell.position_um = position.map(|coordinate| coordinate.clamp(min, max)).into();
        }
        // Use volume as the authoritative size so division can conserve it.
        cell.volume_um3 =
            // Stop growth at the division threshold or the domain volume cap.
            (cell.volume_um3 + rule.per_step).min(rule.division_volume.unwrap_or(max_volume));
        // Test whether this active cell reached its division threshold.
        if rule
            // Only configured populations can divide.
            .division_volume
            // Include exact equality, matching the capacity projection.
            .is_some_and(|limit| cell.volume_um3 >= limit)
        {
            // Draw the daughter axis only when division actually occurs.
            let direction = sample_direction(rng);
            // Give the retained parent half the capped pre-division volume.
            cell.volume_um3 *= 0.5;
            // Equal offsets by the new radius make the equal-volume daughters tangent before walls.
            let offset = (direction * cell.diameter_um()) / 2.0;
            // Preserve the original center as the midpoint of the pair.
            let center = Vector3::from(cell.position_um);
            // Place the new daughter on the positive side of the axis.
            let position_um = (center + offset).into();
            // Move the retained parent the same distance in the opposite direction.
            cell.position_um = (center - offset).into();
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
                // Give both descendants the same volume to preserve the total.
                volume_um3: cell.volume_um3,
            });
            // Reserve the next unique ID for any later birth.
            agents.next_id += 1;
        }
    }
    // Append and index births in parent order before the contact phase begins.
    agents.append(daughters);
}
