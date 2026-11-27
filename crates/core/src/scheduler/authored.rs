//! Transactional rule execution for authored models.
//!
//! The fixed scheduler keeps its baseline draw order. Authored programs reuse the same
//! field, movement, division and contact kernels, with private agent drafts and sparse
//! field writes until capacity and expression checks have passed.

// Stage mutations separately from expression evaluation.
mod effects;
// Keep rule observations tied to the original geometry and authored state.
mod observe;
// Form typed proposals before applying any group-local writes.
mod proposal;

use super::{
    StepInputs, StepPhase, advance_fields, apply_mechanics, lifecycle, validate_dependencies,
};
use crate::{
    Cell, MAX_CELLS, ScalarField,
    behavior::{ActiveEffects, CellState, Rules, killed_cells, observe_fates},
    diagnostic::DiagnosticCode,
    environment::spatial::SpatialGrid,
    math::sphere_volume,
    state::agent::Agents,
};
use anyhow::{Context, Result, ensure};
use effects::Working;
use observe::Snapshot;
use proposal::Group;
use rand::{RngExt, rngs::SmallRng};
use somasim_model::rules::{Dimension, Expr, Lifecycle, RuleProgram, Value, ValueType};
use std::{
    // Lazy per-step caches borrow the same generation as the observation snapshots.
    cell::OnceCell,
    collections::{BTreeSet, HashMap},
    time::{Duration, Instant},
};

/// State shared by the scheduler and completed-state measurements.
pub(crate) struct Program {
    /// Immutable compiled type layouts and behavior definitions.
    definitions: RuleProgram,
    /// Concrete type index for each native rule slot.
    type_slots: Vec<usize>,
    /// Internal native slot for each type eligible for direct creation.
    creation_slots: Vec<Option<usize>>,
    /// Initial sphere diameters in type order, in µm.
    diameters: Vec<f64>,
    /// Boundary between named populations and internal creation slots.
    named_populations: usize,
    /// Physical duration of a transition in minutes.
    dt: f64,
    /// Persistent authored state keyed by the stable live agent ID.
    live: HashMap<u64, AgentState>,
}

/// Owned per-agent data separates persistent state from immutable rule definitions.
#[derive(Clone)]
struct AgentState {
    /// Immediate container, or absence for free agents.
    parent: Option<u64>,
    /// Completed index at which this identity entered the world.
    born: u32,
    /// Agent-owned values in the compiled type's state order.
    values: Vec<Value>,
    /// One-shot events consumed by the next observation phase.
    events: Vec<Lifecycle>,
}

impl Program {
    /// Bind an authored program to prepared population and field slots.
    ///
    /// # Parameters
    /// - `definitions`: Checked definitions in compiler type order.
    /// - `type_slots`: The type occupying each native rule slot.
    /// - `creation_slots`: Optional internal slot of each directly creatable type.
    /// - `diameters`: Validated initial sphere diameters in type order, in µm.
    /// - `named_populations`: Count of authored populations preceding the internal slots.
    /// - `dt`: Physical time per step in minutes.
    /// - `cells`: Founders already seeded by the standard initializer.
    ///
    /// # Returns
    /// Program with state defaults and creation events for the founders.
    ///
    /// # Errors
    /// Rejects inconsistent slot bindings before the first transition.
    pub(crate) fn new(
        definitions: RuleProgram,
        type_slots: Vec<usize>,
        creation_slots: Vec<Option<usize>>,
        diameters: Vec<f64>,
        named_populations: usize,
        dt: f64,
        cells: &[Cell],
    ) -> Result<Self> {
        // Validate native and authored slots together before seeding persistent state.
        let count = definitions.types.len();
        ensure!(
            count > 0
                && named_populations <= type_slots.len()
                && type_slots.iter().all(|&ty| ty < count)
                && creation_slots.len() == count
                && diameters.len() == count
                && diameters
                    .iter()
                    .all(|value| value.is_finite() && *value > 0.0)
                && creation_slots
                    .iter()
                    .enumerate()
                    .all(|(ty, slot)| slot.is_none_or(
                        |slot| slot >= named_populations && type_slots.get(slot) == Some(&ty)
                    ))
                && cells
                    .iter()
                    .all(|cell| cell.population.index() < named_populations)
                && dt.is_finite()
                && dt > 0.0,
            DiagnosticCode::InvalidRuleValue
                .error("inconsistent authored program slots or time step")
        );
        // Install immutable layouts before instantiating state for founder IDs.
        let mut program = Self {
            definitions,
            type_slots,
            creation_slots,
            diameters,
            named_populations,
            dt,
            live: HashMap::new(),
        };
        // Initialize every founder as a free actor at completed step zero.
        program.live = cells
            .iter()
            .map(|cell| (cell.id, program.initial(program.ty(cell), 0, None)))
            .collect();
        Ok(program)
    }

    /// Resolve a concrete type from a native rule slot so type transitions require no duplicated live metadata.
    ///
    /// # Parameters
    /// - `self`: Installed slot mapping.
    /// - `cell`: A member of this program in a starting or tentative generation.
    ///
    /// # Returns
    /// Index in the compiled type definitions.
    pub(crate) fn ty(&self, cell: &Cell) -> usize {
        // Translate the current native rule slot into the layout for authored state.
        self.type_slots[cell.population.index()]
    }

    /// Inspect the direct containment edge from the last committed state.
    ///
    /// # Parameters
    /// - `self`: Program owning agent state.
    /// - `id`: Stable agent identity.
    ///
    /// # Returns
    /// The direct parent ID, when present.
    pub(crate) fn parent(&self, id: u64) -> Option<u64> {
        // Use the stable handle because storage slots can change at commit.
        self.live.get(&id)?.parent
    }

    /// Expose committed state with the type layout that supplies its field names.
    ///
    /// # Parameters
    /// - `self`: Program that owns the completed authored state.
    /// - `id`: Stable identity to look up.
    ///
    /// # Returns
    /// Values in type-slot order if the identity is still live.
    pub(crate) fn values(&self, id: u64) -> Option<&[Value]> {
        // Borrow the committed values so observation cannot update them.
        Some(&self.live.get(&id)?.values)
    }

    /// Read a measurement guard through the same evaluator as behavioral rules.
    ///
    /// # Parameters
    /// - `self`: Program with committed state and type layouts.
    /// - `cells`: Ordered live cells from the completed boundary.
    /// - `cell`: Agent selected by the measurement.
    /// - `fields`: Grid slots at the same boundary.
    /// - `step`: Completed step index.
    /// - `expr`: Boolean expression checked for the selected agent.
    ///
    /// # Returns
    /// Whether the agent satisfies the predicate.
    ///
    /// # Errors
    /// Returns a field or expression evaluation error.
    pub(crate) fn predicate(
        &self,
        cells: &[Cell],
        cell: &Cell,
        fields: &[Option<ScalarField>],
        step: u32,
        expr: &Expr,
    ) -> Result<bool> {
        // Evaluate measurements from the completed boundary shared by all exports.
        Ok(Snapshot {
            program: self,
            cells,
            fields,
            step,
            cell,
            // Completed measurements do not share the rule-planning cache.
            nearest_index: None,
        }
        .eval(expr, &[])?
        .boolean())
    }

    /// Create independent state defaults and queue a creation event without exposing the new agent to current decisions.
    ///
    /// # Parameters
    /// - `self`: Program storing immutable defaults.
    /// - `ty`: Concrete type slot.
    /// - `born`: Step index at which the agent becomes live.
    /// - `parent`: Immediate containing agent if created in a compartment.
    ///
    /// # Returns
    /// Owned state for the new agent.
    fn initial(&self, ty: usize, born: u32, parent: Option<u64>) -> AgentState {
        // Build a fresh value vector in layout order for this new identity.
        AgentState {
            parent,
            born,
            // Queue the creation handler for the first transition in which this actor can take part.
            events: vec![Lifecycle::Creation],
            values: self.definitions.types[ty]
                .state
                .iter()
                .map(|slot| slot.initial)
                .collect(),
        }
    }

    /// Walk parent links to match a type selector, including descendants.
    ///
    /// # Parameters
    /// - `self`: Program whose parent table was cycle-checked.
    /// - `ty`: Actual concrete type.
    /// - `requested`: Candidate type or ancestor.
    ///
    /// # Returns
    /// Whether the actual type satisfies the selector.
    fn matches(&self, mut ty: usize, requested: usize) -> bool {
        // Walk the validated single-parent chain so a selector also matches descendants.
        loop {
            if ty == requested {
                return true;
            }
            let Some(parent) = self.definitions.types[ty].parent else {
                return false;
            };
            ty = parent;
        }
    }

    /// Resolve a possible daughter transition on an accepted division. A missing transition takes no random draw.
    ///
    /// # Parameters
    /// - `self`: Program with validated target populations.
    /// - `cell`: Retained parent before the split.
    /// - `rng`: Tentative run stream following the parent’s motion.
    ///
    /// # Returns
    /// Native rule slot inherited or selected for the daughter.
    fn daughter_slot(&self, cell: &Cell, rng: &mut SmallRng) -> usize {
        // Preserve the original population and consume zero draws when no transition exists.
        let Some(rule) = self.definitions.types[self.ty(cell)].division_transition else {
            return cell.population.index();
        };
        // Test the configured transition once for this daughter.
        if rng.random::<f64>() >= rule.probability {
            return cell.population.index();
        }
        // A daughter transition binds to a named population with its own native behavior.
        self.type_slots[..self.named_populations]
            .iter()
            .position(|&ty| ty == rule.daughter_type)
            .expect("validated unique transition population")
    }
}

/// Advance one authored step while keeping the committed state available on failure.
///
/// # Parameters
/// - `agents`: Live cells and their ID allocator.
/// - `program`: Authored state and compiled rule definitions.
/// - `inputs`: Fixed settings and field slots at the world boundary.
/// - `rng`: Committed random stream.
/// - `observe`: Phase duration callback.
///
/// # Returns
/// Success after agent and field commits, contact and transport.
///
/// # Errors
/// Returns a missing field, invalid expression, or capacity error without publishing a partial step.
pub(crate) fn step(
    agents: &mut Agents,
    program: &mut Program,
    inputs: StepInputs<'_>,
    rng: &mut SmallRng,
    observe: &mut dyn FnMut(StepPhase, Duration),
) -> Result<()> {
    // Unpack the single world boundary before borrowing the grids for observations.
    let StepInputs {
        rules,
        fields,
        bounds,
        mechanics,
        snapshot_contacts,
        step,
        pool,
    } = inputs;
    let started = Instant::now();
    // Check all required grids before opening the tentative random stream.
    validate_dependencies(rules, fields)?;
    // Include authored hazards and interaction modulation in the preflight.
    for ty in &program.definitions.types {
        let required = ty.field_hazards.iter().map(|hazard| hazard.field).chain(
            ty.interaction
                .as_ref()
                .and_then(|rule| rule.modulation)
                .map(|modulation| modulation.field),
        );
        for slot in required {
            ensure!(
                fields.get(slot).is_some_and(Option::is_some),
                DiagnosticCode::UnavailableField.error(format_args!(
                    "authored type {} needs field slot {slot}",
                    ty.id
                ))
            );
        }
    }
    observe(StepPhase::Validation, started.elapsed());
    // Hold random draws privately until the transition passes its fallible phases.
    let mut trial = rng.clone();

    let started = Instant::now();
    // Resolve local interactions against the frozen free-agent geometry.
    let killed = attacks(program, &agents.cells, rules, fields, &mut trial);
    observe(StepPhase::LocalInteractions, started.elapsed());
    let started = Instant::now();
    // Apply fixed fate precedence before planning any authored writes.
    let states = fates(program, &agents.cells, rules, fields, &killed, &mut trial);
    observe(StepPhase::FieldSensing, started.elapsed());

    let started = Instant::now();
    // Open a private generation for accepted groups and contested field supply.
    let mut working = Working::new(agents, program, &states);
    let mut active = Vec::new();
    let max_volume = sphere_volume(bounds[1] - bounds[0]);
    // The first eligible Nearest query can index the frozen centers once for this phase.
    let nearest_index = OnceCell::new();
    // Stable slots connect each actor to the original cells and fate observations.
    for (slot, (cell, state)) in agents.cells.iter().zip(states).enumerate() {
        // Give eligible fixed exchange first access to each node for this actor.
        if working.exchanges(program, cell.id, state) {
            working.fixed_exchange(cell, rules, fields);
        }
        // A slot removed by a previous authored group still observes the starting
        // snapshot and draws for enabled groups. Its proposals fail at resolution.
        if working.died_before_rules(cell.id) {
            continue;
        }
        // Stage native growth and movement from starting fields for active agents.
        if state == CellState::Growing {
            active.push((
                cell.id,
                rules[cell.population.index()].active_effects(cell, fields, max_volume),
            ));
        }
        // Freeze each rule observation on the same starting generation.
        let snapshot = Snapshot {
            program,
            cells: &agents.cells,
            fields,
            step,
            cell,
            // The broad phase and the actor slot both describe the starting slice.
            nearest_index: Some((slot, &nearest_index)),
        };
        // Keep all rule invocations on the same original snapshot for this actor.
        stage_rules(&snapshot, &mut working, bounds, &mut trial)?;
    }
    let plan_elapsed = started.elapsed();

    let started = Instant::now();
    // Reserve capacity only for native divisions whose parent survived authored actions.
    let births = active
        .iter()
        .filter(|(id, effect)| effect.divide && working.agents.contains_key(id))
        .count();
    ensure!(
        working.agents.len() + births <= MAX_CELLS,
        DiagnosticCode::CellCapacity.error(format_args!(
            "authored transition exceeds {MAX_CELLS} live agents"
        ))
    );
    observe(StepPhase::CapacityCheck, started.elapsed());
    let started = Instant::now();
    // Commit each node once after capacity validation succeeds.
    for ((field, node), value) in working.nodes.drain() {
        fields[field]
            .as_mut()
            .expect("validated field")
            .commit_exchange(node, value);
    }
    observe(
        StepPhase::ExchangeAndRemoval,
        started.elapsed() + plan_elapsed,
    );

    let started = Instant::now();
    // Apply native movement and lifecycle to the accepted generation before contact.
    apply_active(&mut working, program, active, bounds, step + 1, &mut trial);
    observe(StepPhase::MovementGrowthDivision, started.elapsed());
    let started = Instant::now();
    // Expose accepted free agents and newborns to the selected world contact solver.
    let mut visible: Vec<_> = working
        .agents
        .values()
        .filter(|agent| agent.state.parent.is_none())
        .map(|agent| agent.cell.clone())
        .collect();
    // Integrate contact only after the preceding lifecycle changes are reflected in geometry.
    apply_mechanics(
        &mut visible,
        bounds,
        mechanics,
        snapshot_contacts,
        &mut trial,
        pool,
    );
    // Reattach corrected centers by stable ID because the contact slice omits contained agents.
    for cell in visible {
        working.agents.get_mut(&cell.id).unwrap().cell.position_um = cell.position_um;
    }
    // Publish host movement into contained positions after contact has finished.
    working.sync_positions();
    // Publish ordered agent state and the matching ID lookup from the same accepted drafts.
    program.live.clear();
    agents.replace_generation(
        working.next_id,
        working.agents.into_values().map(|agent| {
            // State and geometry share the accepted record's stable ID.
            program.live.insert(agent.cell.id, agent.state);
            agent.cell
        }),
    );
    // Advance the committed random stream alongside the accepted generation.
    *rng = trial;
    observe(StepPhase::Mechanics, started.elapsed());
    // Transport the post-exchange grids for the following transition.
    advance_fields(fields, pool, observe);
    Ok(())
}

/// Stage one actor's rules in declaration and event order. Observations use the
/// starting snapshot even when an earlier accepted group has moved or removed a target.
///
/// # Parameters
/// - `snapshot`: Starting state and field references for the current actor.
/// - `working`: Accepted drafts and field-node edits for this transition.
/// - `bounds`: Cubic wall coordinates in µm for geometry actions.
/// - `trial`: Tentative stream consumed by eligible groups in order.
///
/// # Returns
/// Success once all enabled invocations have been evaluated and staged.
///
/// # Errors
/// Propagates failed observations, nonfinite expressions, and projected capacity errors.
fn stage_rules(
    snapshot: &Snapshot<'_>,
    working: &mut Working,
    bounds: [f64; 2],
    trial: &mut SmallRng,
) -> Result<()> {
    // Both the event queue and the rule slots come from the observation boundary.
    let program = snapshot.program;
    // Keep the stable ID available for event lookup and error context.
    let cell = snapshot.cell;
    // Traverse the concrete type's resolved rules in their declared order.
    for rule in &program.definitions.types[program.ty(cell)].rules {
        // A nested release can queue more than one event of the same kind.
        // Each committed event gets a separate invocation and stochastic draw.
        let invocations = rule.event.map_or(1, |event| {
            // Count only events queued at the starting boundary for this actor.
            program.live[&cell.id]
                .events
                .iter()
                .filter(|&&queued| queued == event)
                .count()
        });
        // Skip inactive handlers before evaluating their possibly fallible observations.
        if invocations == 0 {
            continue;
        }
        // Collect bindings in order so each expression can refer to earlier locals.
        let locals = rule
            .observations
            .iter()
            .try_fold(Vec::new(), |mut values, expr| -> Result<_> {
                // Use the original state and previously collected bindings.
                values.push(snapshot.eval(expr, &values)?);
                Ok(values)
            })
            .with_context(|| format!("observing rule {} on agent {}", rule.name, cell.id))?;
        // The bindings are shared, while each invocation can consume its own draws.
        for _ in 0..invocations {
            // Finish proposing this invocation's groups before applying them in order.
            for group in Group::evaluate(snapshot, &locals, &rule.statements, trial)
                .with_context(|| format!("evaluating rule {} on agent {}", rule.name, cell.id))?
            {
                // Stage writes using the same actor and field boundary that supplied the proposal.
                working.apply(group, snapshot, bounds, trial)?;
            }
        }
    }
    // A rejected individual group may leave no write and still complete this actor.
    Ok(())
}

/// Stage native and extended local attacks on free agents. Return marks in the original slot order for fate evaluation.
///
/// # Parameters
/// - `program`: Type definitions and starting containment.
/// - `cells`: Ordered starting generation.
/// - `rules`: Fixed attack settings indexed by native slot.
/// - `fields`: Pre-exchange grids for attack modulation.
/// - `rng`: Tentative run stream.
///
/// # Returns
/// One kill flag per starting cell, including false for contained agents.
fn attacks(
    program: &Program,
    cells: &[Cell],
    rules: &[Rules],
    fields: &[Option<ScalarField>],
    rng: &mut SmallRng,
) -> Vec<bool> {
    // Keep starting slots so free-agent contact marks can be scattered back afterward.
    let visible: Vec<_> = cells
        .iter()
        .enumerate()
        .filter(|(_, cell)| program.parent(cell.id).is_none())
        .collect();
    let geometry: Vec<_> = visible.iter().map(|(_, cell)| (*cell).clone()).collect();
    // Give native interactions the first marks and draws.
    let mut staged = killed_cells(&geometry, rules, rng);
    // Expand the empty fast path to one false mark per free agent.
    staged.resize(visible.len(), false);
    // Choose a broad-phase width that covers every authored attack radius in use.
    let max_radius = program
        .definitions
        .types
        .iter()
        .filter_map(|ty| ty.interaction.as_ref())
        .map(|rule| rule.radius_um)
        .fold(0.0, f64::max);
    // Skip the extra pass when no authored interaction can reach a neighbor.
    if max_radius > 0.0 {
        let spatial = SpatialGrid::new(geometry.iter().map(|cell| cell.position_um), max_radius);
        for (slot, cell) in geometry.iter().enumerate() {
            let Some(rule) = &program.definitions.types[program.ty(cell)].interaction else {
                continue;
            };
            // Sample modulation once at the attacking cell before any field exchange.
            let multiplier = rule.modulation.map_or(1.0, |modulation| {
                let value = fields[modulation.field]
                    .as_ref()
                    .expect("validated field")
                    .sample(cell.position_um);
                (1.0 + modulation.gain * value).min(modulation.max_multiplier)
            });
            // Cap the modulated per-neighbor probability at one.
            let chance = (rule.kill_probability * multiplier).min(1.0);
            for target in spatial.candidates(slot) {
                let local = &geometry[target];
                // Consume a draw only for an unmarked target that meets the exact type and distance conditions.
                if target != slot
                    && !staged[target]
                    && rule
                        .target_types
                        .iter()
                        .any(|&ty| program.matches(program.ty(local), ty))
                    && observe::distance_squared(cell.position_um, local.position_um)
                        < rule.radius_um.powi(2)
                    && rng.random::<f64>() < chance
                {
                    staged[target] = true;
                }
            }
        }
    }
    // Keep contained slots unmarked when translating from the free-agent view.
    let mut result = vec![false; cells.len()];
    for ((original, _), killed) in visible.into_iter().zip(staged) {
        result[original] = killed;
    }
    result
}

/// Apply fixed thresholds before additional hazard draws. A cell with a fixed lethal fate needs no stochastic hazard test.
///
/// # Parameters
/// - `program`: Authored hazard definitions and step duration.
/// - `cells`: Ordered starting generation.
/// - `rules`: Fixed field responses.
/// - `fields`: Starting concentration grids.
/// - `killed`: Earlier contact kill marks by starting slot.
/// - `rng`: Tentative run stream.
///
/// # Returns
/// Staged fate for every starting cell.
fn fates(
    program: &Program,
    cells: &[Cell],
    rules: &[Rules],
    fields: &[Option<ScalarField>],
    killed: &[bool],
    rng: &mut SmallRng,
) -> Vec<CellState> {
    // Apply native kill marks and concentration thresholds before authored hazards.
    let mut fates = observe_fates(cells, rules, fields, killed);
    // Expand the no-fate fast path to the default growth state.
    fates.resize(cells.len(), CellState::Growing);
    for (cell, fate) in cells.iter().zip(&mut fates) {
        // Preserve lethal precedence and avoid hazard draws for agents already marked.
        if matches!(fate, CellState::Dead | CellState::Killed) {
            continue;
        }
        for hazard in &program.definitions.types[program.ty(cell)].field_hazards {
            let concentration = fields[hazard.field]
                .as_ref()
                .expect("validated field")
                .sample(cell.position_um);
            // Convert the concentration-scaled rate to a one-step event probability.
            if rng.random::<f64>() < -(-hazard.sensitivity * concentration * program.dt).exp_m1() {
                *fate = CellState::Dead;
                break;
            }
        }
    }
    fates
}

/// Commit motion, growth, and division for agents remaining after resolved actions. Newborns enter after the parent traversal.
///
/// # Parameters
/// - `working`: Validated tentative generation.
/// - `program`: Type transitions and inheritance policy.
/// - `active`: Native effects aligned by stable ID.
/// - `bounds`: Cubic wall limits in µm.
/// - `completed`: Step index that will own the new births.
/// - `rng`: Tentative stream for movement and division.
///
/// # Returns
/// Updates live drafts and their queued lifecycle events.
fn apply_active(
    working: &mut Working,
    program: &Program,
    active: Vec<(u64, ActiveEffects)>,
    bounds: [f64; 2],
    completed: u32,
    rng: &mut SmallRng,
) {
    // Defer insertion to keep active traversal and the draw order tied to starting IDs.
    let mut newborns = Vec::new();
    for (id, effect) in active {
        // Cancel native effects when a parent lost eligibility through an authored removal.
        let Some(agent) = working.agents.get_mut(&id) else {
            continue;
        };
        // The containing agent supplies a world position; internal coordinates are undefined.
        if agent.state.parent.is_none() {
            lifecycle::move_cell(&mut agent.cell, &effect, bounds, rng);
        }
        // Apply the planned growth before splitting the sphere.
        agent.cell.volume_um3 = effect.volume_um3;
        if !effect.divide {
            continue;
        }
        // Choose the native slot before initializing daughter state.
        let slot = program.daughter_slot(&agent.cell, rng);
        let mut daughter =
            lifecycle::divide(&mut agent.cell, working.next_id, effect.division, rng);
        working.next_id += 1;
        daughter.population = crate::PopulationId::from_index(slot);
        let mut state = program.initial(program.ty(&daughter), completed, agent.state.parent);
        // Transfer compatible per-agent state after daughter defaults exist.
        inherit(program, agent, &daughter, &mut state);
        // Let the parent observe division in the next starting snapshot.
        agent.state.events.push(Lifecycle::Division);
        newborns.push(effects::Draft {
            cell: daughter,
            state,
        });
    }
    // Make daughters visible to mechanics after every original actor is processed.
    for newborn in newborns {
        working.agents.insert(newborn.cell.id, newborn);
    }
}

/// Copy compatible inherited state by name. Split stores independently of spherical volume to conserve the modeled amount.
///
/// # Parameters
/// - `program`: Checked parent and daughter layouts.
/// - `parent`: Retained parent whose amount stores are debited.
/// - `daughter`: Newborn carrying the selected native slot.
/// - `state`: Newborn defaults that receive compatible inherited values.
///
/// # Returns
/// Updates both state records without mutating their shared definitions.
fn inherit(
    program: &Program,
    parent: &mut effects::Draft,
    daughter: &Cell,
    state: &mut AgentState,
) {
    // Resolve state names through the original and new type layouts independently.
    let parent_layout = &program.definitions.types[program.ty(&parent.cell)].state;
    let daughter_layout = &program.definitions.types[program.ty(daughter)].state;
    for (slot, child) in daughter_layout.iter().enumerate() {
        // Keep the daughter default if the parent lacked this named state.
        let Some(index) = parent_layout
            .iter()
            .position(|entry| entry.name == child.name)
        else {
            continue;
        };
        let parent_value = &mut parent.state.values[index];
        if child.value_type == ValueType::Scalar(Dimension::AMOUNT) {
            let Value::Scalar(amount) = parent_value else {
                unreachable!("checked inheritance")
            };
            // Transfer half of the store and keep any representable remainder with the parent.
            let share = *amount / 2.0;
            *amount -= share;
            state.values[slot] = Value::Scalar(share);
        } else {
            state.values[slot] = *parent_value;
        }
    }
}

/// Project the removal of built-in victims and their entire ownership subtrees before rules resolve any targets.
///
/// # Parameters
/// - `cells`: Starting generation in stable order.
/// - `states`: Built-in fate for every starting slot.
/// - `program`: Starting containment edges.
///
/// # Returns
/// Stable IDs for all agents removed by built-in fates.
fn dead_agents(cells: &[Cell], states: &[CellState], program: &Program) -> BTreeSet<u64> {
    // Collect direct deaths first so ancestry checks are independent of storage order.
    let mut dead: BTreeSet<_> = cells
        .iter()
        .zip(states)
        .filter(|(_, state)| matches!(state, CellState::Dead | CellState::Killed))
        .map(|(cell, _)| cell.id)
        .collect();
    // Follow the full ownership chain so a host's removal drops its subtree in one commit.
    for cell in cells {
        let mut parent = program.parent(cell.id);
        while let Some(id) = parent {
            if dead.contains(&id) {
                dead.insert(cell.id);
                break;
            }
            parent = program.parent(id);
        }
    }
    dead
}
