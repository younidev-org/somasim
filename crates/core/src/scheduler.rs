//! Order observations, biological commits, mechanics, and transport for one transition.
//!
//! Plan attacks, field fates, and active effects from the starting snapshot. Check field
//! dependencies and projected capacity before committing state or the random stream. Apply
//! exchange and removals before movement, growth, and births. Mechanics sees the resulting
//! generation, and transport prepares the field concentrations for the following step.
//!
//! One schedule gives shared-node exchange, newborn visibility, and seeded draw order a
//! single definition. The scheduler reports phase timings as work completes. The world owner
//! publishes the new index only after the transition succeeds.

// Bring the state, rules, and physical operations together at the phase boundary.
use super::{
    // Enforce the same live-cell ceiling as seeding.
    MAX_CELLS,
    // Advance only the grids that occupy active field slots.
    ScalarField,
    // Carry the resolved force settings without parsing model data here.
    SphericalMechanics,
    // Stage biological decisions before exchange or removal.
    behavior::{ActiveEffects, CellState, Rules, killed_cells, observe_fates},
    // Constrain full spheres and resolve overlap after lifecycle commits.
    environment::mechanics::{confine, integrate_forces, relax_contacts, relax_snapshot},
    // Reuse ordered agent storage and shared geometry for motion and birth.
    math::sphere_volume,
    state::agent::Agents,
};
use crate::diagnostic::DiagnosticCode;
// Report invalid field references or capacity before publishing a new state.
use anyhow::{Result, ensure};
// Stage and commit draws through the same run-local random stream.
use rand::rngs::SmallRng;
// Measure elapsed phase time independently of simulated time.
use std::time::{Duration, Instant};

// Keep lifecycle writes separate from phase ordering.
/// Authored programs share the numerical kernels while adding transactional biological effects.
pub(crate) mod authored;
mod lifecycle;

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

/// Bind the world inputs and its observation index for one scheduled step.
pub(crate) struct StepInputs<'a> {
    /// Fixed mechanisms in native population-slot order.
    pub rules: &'a [Rules],
    /// Grids read during planning and mutated only after capacity validation.
    pub fields: &'a mut [Option<ScalarField>],
    /// Inclusive cubic wall coordinates in µm.
    pub bounds: [f64; 2],
    /// Selected spherical contact policy, when enabled.
    pub mechanics: Option<SphericalMechanics>,
    /// Select independent overlap updates when no force law is configured.
    pub snapshot_contacts: bool,
    /// Index of the starting completed state.
    pub step: u32,
    /// Bounded worker pool for immutable numerical kernels, if explicitly selected.
    pub pool: Option<&'a rayon::ThreadPool>,
}

/// Advance the supplied agents and fields through one ordered transition. Validate field slots
/// and projected capacity before committing state or randomness, so the caller can retain its
/// last completed state on rejection.
///
/// # Parameters
/// - `agents`: Mutable live-cell storage and next agent ID.
/// - `inputs`: Resolved world settings, field slots, and optional worker pool.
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
    inputs: StepInputs<'_>,
    rng: &mut SmallRng,
    observe: &mut dyn FnMut(StepPhase, Duration),
) -> Result<()> {
    // The fixed scheduler does not use the starting step index.
    let StepInputs {
        rules,
        fields,
        bounds: bounds_um,
        mechanics,
        snapshot_contacts,
        pool,
        ..
    } = inputs;
    // Stage all fallible biological work before mutation.
    let plan = plan_step(agents, rules, fields, bounds_um, rng, observe)?;
    // Publish the RNG and biological changes only after capacity validation.
    commit_biology(agents, rules, fields, bounds_um, rng, plan, observe);
    // Resolve walls and contacts on the post-division generation.
    let started = Instant::now();
    apply_mechanics(
        &mut agents.cells,
        bounds_um,
        mechanics,
        snapshot_contacts,
        rng,
        pool,
    );
    observe(StepPhase::Mechanics, started.elapsed());
    // Supply and transport prepare concentrations for the next step.
    advance_fields(fields, pool, observe);
    // Let the world publish only after all phases succeed.
    Ok(())
}

/// Staged biological decisions aligned with the starting storage slots.
struct StepPlan {
    /// Staged fates, or an empty vector if sensing was skipped.
    states: Vec<CellState>,
    /// Active effects in starting-slot order.
    effects: Vec<Option<ActiveEffects>>,
    /// Random stream after staged interaction draws.
    trial_rng: SmallRng,
}

/// Evaluate biological decisions and capacity against the starting snapshot.
///
/// # Parameters
/// - `agents`: Starting live cells and identity allocator.
/// - `rules`: Resolved population rules.
/// - `fields`: Starting scalar grids in declaration order.
/// - `bounds_um`: Cubic bounds in µm.
/// - `rng`: Committed RNG to clone for tentative attack draws.
/// - `observe`: Reports completed phase timings.
///
/// # Returns
/// A plan for the commit phases.
///
/// # Errors
/// Returns an error on unavailable field dependencies or oversized generation.
fn plan_step(
    agents: &Agents,
    rules: &[Rules],
    fields: &[Option<ScalarField>],
    bounds_um: [f64; 2],
    rng: &SmallRng,
    observe: &mut dyn FnMut(StepPhase, Duration),
) -> Result<StepPlan> {
    // Start with validation so rejected steps cannot publish successful mutation timings.
    let mut started = Instant::now();
    // Check all field dependencies before advancing the tentative RNG.
    validate_dependencies(rules, fields)?;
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
    // Evaluate active behavior using the same starting snapshot as the fates.
    let effects = stage_active_effects(agents, rules, fields, bounds_um, &states);
    // Count the same staged divisions that will be committed.
    check_capacity(agents.cells.len(), &states, &effects)?;
    // Report capacity only when it passes.
    observe(StepPhase::CapacityCheck, started.elapsed());
    // Retain the slot alignment and tentative draws together.
    Ok(StepPlan {
        states,
        effects,
        trial_rng,
    })
}

/// Check the resolved dependencies of all populations before observation.
///
/// # Parameters
/// - `rules`: Resolved population rules.
/// - `fields`: Grid slots supplied for this step.
///
/// # Returns
/// Success if every required grid is present and active.
///
/// # Errors
/// Returns an error for a missing or inactive required slot.
fn validate_dependencies(rules: &[Rules], fields: &[Option<ScalarField>]) -> Result<()> {
    // Validate all rule references before any stochastic or mutable phase starts.
    ensure!(
        // Read the configured population rules, including those without live cells.
        rules
            // Walk rule sets in their resolved declaration order.
            .iter()
            // Include both exchange and gradient observations in field dependency checks.
            .all(|rule| rule
                .field_rules
                // Check exchange targets before the optional gradient dependency.
                .iter()
                // Read the resolved slot carried by each exchange effect.
                .map(|rule| rule.exchange.field.0)
                // Include gradient-only fields even when they have no exchanges.
                .chain(rule.chemotaxis.map(|rule| rule.field_index))
                // Require each slot to exist and contain an active grid.
                .all(|slot| fields.get(slot).is_some_and(Option::is_some))),
        // Report the unresolved dependency before any state changes.
        DiagnosticCode::UnavailableField.error("cell rule references an unavailable scalar field")
    );
    // The observation and commit phases can now index required fields.
    Ok(())
}

/// Stage the motion, volume, and birth decision for each active survivor.
///
/// # Parameters
/// - `agents`: Starting cells in traversal order.
/// - `rules`: Resolved population rules.
/// - `fields`: Pre-exchange grid snapshot.
/// - `bounds_um`: Cubic domain bounds in µm.
/// - `states`: Staged fates, or an empty slice if sensing was skipped.
///
/// # Returns
/// Optional effects by starting slot for capacity and commit.
fn stage_active_effects(
    agents: &Agents,
    rules: &[Rules],
    fields: &[Option<ScalarField>],
    bounds_um: [f64; 2],
    states: &[CellState],
) -> Vec<Option<ActiveEffects>> {
    // Stage active effects by original slot so deaths and arrest suppress division.
    let max_volume = sphere_volume(bounds_um[1] - bounds_um[0]);
    // Keep the starting slots until exchange and removal have committed.
    agents
        .cells
        // Read each starting agent before removals shift storage.
        .iter()
        // Use the original slot to retrieve its staged fate.
        .enumerate()
        // Emit one optional proposal per original cell.
        .map(|(index, cell)| {
            // A skipped fate pass preserves any existing arrest flag.
            let active = states
                .get(index)
                // Fall back to the existing arrest flag when no fate pass ran.
                .map_or(!cell.arrested, |state| *state == CellState::Growing);
            // Dead and arrested cells emit no active effects and consume no draws.
            active.then(|| rules[cell.population.index()].active_effects(cell, fields, max_volume))
        })
        // Preserve slot alignment until the scheduler projects capacity.
        .collect()
}

/// Commit the validated biological plan before mechanical work.
///
/// # Parameters
/// - `agents`: Live storage and next stable ID.
/// - `rules`: Resolved rules supplying exchanges.
/// - `fields`: Grids receiving ordered exchanges.
/// - `bounds_um`: Cubic limits in µm.
/// - `rng`: Committed stream updated by the successful plan.
/// - `plan`: Validated biological proposals and trial RNG.
/// - `observe`: Reports completed phase timings.
///
/// # Returns
/// Applies exchange, fates, motion, and births in place.
fn commit_biology(
    agents: &mut Agents,
    rules: &[Rules],
    fields: &mut [Option<ScalarField>],
    bounds_um: [f64; 2],
    rng: &mut SmallRng,
    plan: StepPlan,
    observe: &mut dyn FnMut(StepPhase, Duration),
) {
    // Begin timing the lifecycle commit.
    let started = Instant::now();
    // Both fallible checks precede this commit. A rejected step needs no state rollback.
    *rng = plan.trial_rng;
    // Commit exchange and deaths while positions still match the observation phase.
    apply_cell_states(agents, rules, plan.states, fields);
    // Attribute exchange and deaths to the same commit.
    observe(StepPhase::ExchangeAndRemoval, started.elapsed());
    // Time the active behaviors before mechanics.
    let started = Instant::now();
    // Update active survivors and append staged daughters before resolving geometry.
    lifecycle::move_grow_and_divide(agents, plan.effects.into_iter().flatten(), bounds_um, rng);
    // Close the growth phase after all births are visible.
    observe(StepPhase::MovementGrowthDivision, started.elapsed());
}

/// Resolve walls and contact from the geometry after biological commits.
///
/// # Parameters
/// - `cells`: Survivors and daughters in traversal order.
/// - `bounds_um`: Cubic bounds in µm.
/// - `mechanics`: Optional spherical force settings.
/// - `snapshot_contacts`: Use independent overlap corrections when no force law is configured.
/// - `rng`: Run stream for degenerate pairs.
/// - `pool`: Bounded worker pool for the selected snapshot-based kernel.
///
/// # Returns
/// Updates centers using the selected solver.
fn apply_mechanics(
    cells: &mut [crate::Cell],
    bounds_um: [f64; 2],
    mechanics: Option<SphericalMechanics>,
    snapshot_contacts: bool,
    rng: &mut SmallRng,
    pool: Option<&rayon::ThreadPool>,
) {
    // Include wall handling in the mechanics measurement.
    // Include arrested cells and newborns in the wall pass.
    for cell in cells.iter_mut() {
        // Account for the latest radius, which growth or division can change.
        confine(cell, bounds_um);
    }
    // Use the confined, post-division geometry for contact.
    if let Some(settings) = mechanics {
        // Evaluate forces on one snapshot and apply the bounded displacement separately.
        integrate_forces(cells, bounds_um, settings, rng, pool);
    } else if snapshot_contacts {
        // Update disjoint destinations from one immutable geometry per sweep.
        relax_snapshot(cells, bounds_um, rng, pool);
    } else {
        // Preserve the legacy positional trajectory for existing models.
        relax_contacts(cells, bounds_um, rng);
    }
}

/// Advance field supplies and transport after cell and mechanics commits.
///
/// # Parameters
/// - `fields`: Mutable grids in declaration order.
/// - `pool`: Bounded worker pool for disjoint destination slabs.
/// - `observe`: Reports wall time per active field.
///
/// # Returns
/// Publishes concentrations visible on the next step.
fn advance_fields(
    fields: &mut [Option<ScalarField>],
    pool: Option<&rayon::ThreadPool>,
    observe: &mut dyn FnMut(StepPhase, Duration),
) {
    // Preserve declaration indices when skipping inactive slots.
    for (slot, field) in fields.iter_mut().enumerate() {
        // Inactive fields perform no transport work.
        if let Some(field) = field {
            // Start timing only this field's advance.
            let started = Instant::now();
            // Transport post-exchange concentrations for the next observation phase.
            field.advance(pool);
            // Identify the grid by its stable slot so the runtime can label it.
            observe(StepPhase::FieldAdvance(slot), started.elapsed());
        }
    }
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
            // Both field and interaction deaths free their original slots.
            .filter(|state| matches!(state, CellState::Dead | CellState::Killed))
            .count();
        // Count the same proposals that will reserve IDs during commit.
        let births = effects
            .iter()
            // Skip proposals suppressed by arrest or death.
            .flatten()
            // Only a staged division adds a new slot.
            .filter(|effect| effect.divide)
            .count();
        // Reject before writing cells, fields, or the random stream.
        ensure!(
            existing - deaths + births <= MAX_CELLS,
            DiagnosticCode::CellCapacity.error(format_args!(
                "division would exceed the Rust backend limit of {MAX_CELLS} live cells"
            ))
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
