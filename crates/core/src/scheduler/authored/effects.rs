//! Compile starting-snapshot actions into per-group drafts. Merge a group's agent and
//! node patches only after all of its actions pass, so failure cannot leak a partial write.

use super::{
    AgentState, Program, dead_agents,
    observe::{Observed, Snapshot, distance_squared},
};
use crate::{
    Cell, MAX_CELLS, PopulationId, ScalarField,
    behavior::{CellState, Rules},
    diagnostic::DiagnosticCode,
    math::{sample_ball, sphere_volume},
    state::agent::Agents,
};
use anyhow::{Result, ensure};
use rand::{RngExt, rngs::SmallRng};
use somasim_model::rules::{Action, Dimension, Lifecycle, Statement, Value, ValueType};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// Per-node exchange address. Array coordinates have the same meaning as in ScalarField.
type NodeAddress = (usize, [usize; 3]);

/// Bounded placement avoids an unending search in a crowded compartment.
const RELEASE_ATTEMPTS: usize = 64;
/// Leave headroom for the six-neighbor field stencil and finite summaries.
const MAX_AUTHORED_CONCENTRATION: f64 = f64::MAX / 64.0;

/// One proposed agent record with geometry and authored state owned together.
#[derive(Clone)]
pub(super) struct Draft {
    /// Geometry and native type slot used by movement and contact.
    pub cell: Cell,
    /// Persistent values, containment, and pending lifecycle events.
    pub state: AgentState,
}

/// Tentative generation and exchanges for a single step.
pub(super) struct Working {
    /// Accepted drafts keyed by stable ID so publication retains deterministic order.
    pub agents: BTreeMap<u64, Draft>,
    /// Accepted concentrations in µM, keyed by field slot and exchange node.
    pub nodes: HashMap<NodeAddress, f64>,
    /// Next ID after the last accepted allocation.
    pub next_id: u64,
    /// Built-in fate removals that suppress the actor's rule observations.
    dead: BTreeSet<u64>,
    /// Accepted state writes keyed by agent ID and state slot.
    written: HashSet<(u64, usize)>,
}

impl Working {
    /// Stage the survivors of the built-in fate phase. Keep queued events in the immutable
    /// observation state while preparing the next generation without them.
    ///
    /// # Parameters
    /// - `agents`: Committed live storage and ID sequence.
    /// - `program`: Committed authored state.
    /// - `states`: One fixed-rule fate per live agent in storage order.
    ///
    /// # Returns
    /// An unpublished working generation.
    pub(super) fn new(agents: &Agents, program: &Program, states: &[CellState]) -> Self {
        // Resolve built-in removals and their contained descendants before drafting rules.
        let dead = dead_agents(&agents.cells, states, program);
        // Align storage-order fates with cells before rebuilding the tentative generation.
        let drafts = agents
            .cells
            .iter()
            .zip(states)
            .filter_map(|(cell, state)| {
                // Exclude actors removed by the pre-rule fate phase.
                if dead.contains(&cell.id) {
                    return None;
                }
                // Copy committed geometry and state so planning cannot mutate observations.
                let mut draft = Draft {
                    cell: cell.clone(),
                    state: program.live[&cell.id].clone(),
                };
                // Publish fixed arrest in the draft for later native lifecycle rules.
                draft.cell.arrested = *state == CellState::Arrested;
                // One-shot events are visible only during this starting step.
                draft.state.events.clear();
                Some((cell.id, draft))
            })
            .collect();
        Self {
            agents: drafts,
            nodes: HashMap::new(),
            next_id: agents.next_id,
            dead,
            written: HashSet::new(),
        }
    }

    /// Decide whether a fixed field exchange remains eligible after fate resolution. A directly
    /// field-killed agent can make its final exchange if its containing chain survives.
    ///
    /// # Parameters
    /// - `self`: Working generation with built-in and accepted authored removals.
    /// - `program`: Starting parent relations.
    /// - `id`: Stable identity of the exchanging agent.
    /// - `state`: Its fixed-rule fate this step.
    ///
    /// # Returns
    /// Whether it can stage the fixed exchange.
    pub(super) fn exchanges(&self, program: &Program, id: u64, state: CellState) -> bool {
        // An interaction kill cancels the target’s exchange immediately.
        if state == CellState::Killed {
            return false;
        }
        // Field death retains a last exchange only through surviving containment.
        if state == CellState::Dead {
            // Read the original ownership chain for the dying actor.
            let mut parent = program.parent(id);
            while let Some(host) = parent {
                if self.dead.contains(&host) || !self.agents.contains_key(&host) {
                    return false;
                }
                parent = program.parent(host);
            }
            return true;
        }
        self.agents.contains_key(&id)
    }

    /// Distinguish built-in deaths from later authored removals. Only the former suppress observation
    /// and stochastic draws entirely.
    ///
    /// # Parameters
    /// - `self`: Working generation with the built-in death set.
    /// - `id`: Stable identity from the starting generation.
    ///
    /// # Returns
    /// Whether built-in fate resolution suppressed this actor's rules.
    pub(super) fn died_before_rules(&self, id: u64) -> bool {
        self.dead.contains(&id)
    }

    /// Stage a fixed-rule withdrawal and deposit into the same node overlay used by authored
    /// transfers.
    ///
    /// # Parameters
    /// - `self`: Tentative world generation.
    /// - `cell`: Starting cell eligible for fixed exchange.
    /// - `rules`: Fixed field rules by native slot.
    /// - `fields`: Starting grids supplying values for untouched nodes.
    ///
    /// # Returns
    /// Updates the pending node values in configured rule order.
    pub(super) fn fixed_exchange(
        &mut self,
        cell: &Cell,
        rules: &[Rules],
        fields: &[Option<ScalarField>],
    ) {
        // Respect declaration order when rules compete for the same available concentration.
        for behavior in &rules[cell.population.index()].field_rules {
            let exchange = behavior.exchange;
            let slot = exchange.field.0;
            let field = fields[slot].as_ref().expect("validated field");
            // A prescribed face is observable and rejects exchange.
            let Some(node) = field.exchange_node(cell.position_um) else {
                continue;
            };
            // Initialize an untouched node from the frozen lattice and reuse accepted edits afterward.
            let value = self
                .nodes
                .entry((slot, node))
                .or_insert_with(|| field.exchange_value(node));
            // Limit withdrawal to available concentration before adding secretion.
            *value = (*value - exchange.uptake).max(0.0) + exchange.secretion;
        }
    }

    /// Resolve a proposal group against earlier accepted changes. Publish the group's journal
    /// only after all of its effects pass, including checks on intermediate capacity.
    ///
    /// # Parameters
    /// - `self`: Tentative generation and accepted writes for this step.
    /// - `group`: Resolved proposals from one rule invocation.
    /// - `snapshot`: Actor, field grids, and program from the starting observation boundary.
    /// - `bounds`: Inclusive cubic wall coordinates in µm.
    /// - `rng`: Tentative run stream, advanced only for accepted placement.
    ///
    /// # Returns
    /// Success after staging the entire group or discarding an inadmissible group.
    ///
    /// # Errors
    /// Returns a capacity diagnostic if an action prefix exceeds the live limit.
    pub(super) fn apply(
        &mut self,
        group: Group,
        snapshot: &Snapshot<'_>,
        bounds: [f64; 2],
        rng: &mut SmallRng,
    ) -> Result<()> {
        // A vanished actor may still have observed a rule, but it cannot write.
        if group.0.is_empty() || !self.agents.contains_key(&snapshot.cell.id) {
            // Skipping the group leaves both the overlay and placement stream unchanged.
            return Ok(());
        }
        // Only accepted groups can advance the placement stream.
        let mut trial = rng.clone();
        // Keep this group's tentative writes separate from earlier accepted groups.
        let mut context = Transaction {
            // Earlier accepted changes take precedence for conflicts and resource supply.
            working: self,
            // Use type and grid layouts from the same immutable snapshot as the proposal.
            program: snapshot.program,
            // Frozen field values back the overlay until a node is first touched.
            fields: snapshot.fields,
            // Exchange addresses use the starting position, even after a staged move.
            actor: snapshot.cell,
            // Placement must satisfy the configured cube.
            bounds,
            // New agents are first observable at the next completed boundary.
            born: snapshot.step + 1,
            // Allocate patches only as writes occur.
            draft: BTreeMap::new(),
            // Field changes remain private until every action succeeds.
            nodes: HashMap::new(),
            // Reject duplicate writes within one group as well as across groups.
            written: HashSet::new(),
            // A rejected create cannot consume a stable ID.
            next_id: self.next_id,
            // Include already accepted births and removals in the capacity check.
            alive: self.agents.len(),
        };
        // Evaluate the private group in action order against prior accepted effects.
        for effect in group.0 {
            // Reject the full group when any action loses eligibility or fails placement.
            if context.apply(effect, &mut trial).is_none() {
                return Ok(());
            }
            // Bound staged storage as well as the final generation. A later removal
            // cannot make an over-capacity prefix safe to materialize.
            ensure!(
                context.alive <= MAX_CELLS,
                DiagnosticCode::CellCapacity.error(format_args!(
                    "staging authored actions exceeds {MAX_CELLS} live agents"
                ))
            );
        }
        // Release the borrow of earlier accepted drafts before merging this group.
        let Transaction {
            draft,
            nodes,
            written,
            next_id,
            ..
        } = context;
        // Apply replacements and deletions only after the last action has succeeded.
        for (id, agent) in draft {
            match agent {
                Some(agent) => {
                    self.agents.insert(id, agent);
                }
                None => {
                    self.agents.remove(&id);
                }
            }
        }
        // Make updated concentrations available to later contested exchange.
        self.nodes.extend(nodes);
        // Keep conflict markers so a later group cannot overwrite an accepted assignment.
        self.written.extend(written);
        // Publish ID allocation only for the successfully materialized group.
        self.next_id = next_id;
        // Keep draws used by accepted placement and discard draws from rejected groups.
        *rng = trial;
        Ok(())
    }

    /// Copy world positions down intact containment chains after mechanics. Resolve all host
    /// positions before writing any contained agent.
    ///
    /// # Parameters
    /// - `self`: Working generation after world-level contact integration.
    ///
    /// # Returns
    /// All contained positions synchronized with their outermost free container.
    pub(super) fn sync_positions(&mut self) {
        // Position writes are separated from the ownership walk to keep it read-only.
        let positions: Vec<_> = self
            .agents
            .iter()
            .filter_map(|(&id, agent)| {
                // Only contained agents need a host position after world mechanics.
                let mut current = agent.state.parent?;
                // Follow ownership to the free host that participated in contact.
                while let Some(parent) = self.agents[&current].state.parent {
                    current = parent;
                }
                Some((id, self.agents[&current].cell.position_um))
            })
            .collect();
        // Update contained centers after every host lookup has finished.
        for (id, position) in positions {
            self.agents.get_mut(&id).unwrap().cell.position_um = position;
        }
    }
}

/// An atomic proposal. Stochastic draws choose groups before the mutable overlay is consulted.
pub(super) struct Group(Vec<Effect>);

/// Concrete action operands read at the observation boundary.
enum Effect {
    /// State slot and its new canonical value.
    Set(usize, Value),
    /// Travel in µm along an unnormalized direction vector.
    Move(f64, [f64; 3]),
    /// Amount in fmol, field slot, and optional amount-valued state destination.
    Take(f64, usize, Option<usize>),
    /// External deposit in fmol and its field slot.
    Secrete(f64, usize),
    /// Optional stable target proposed for capture.
    Capture(Option<u64>),
    /// Concrete type slot to instantiate within the actor.
    Create(usize),
    /// Optional stable target proposed for release into the next outer compartment.
    Release(Option<u64>),
    /// Optional target whose whole containment subtree will be removed.
    Remove(Option<u64>),
    /// Release direct children, then remove the actor.
    Rupture,
}

impl Group {
    /// Observe guards and operands in authored order. The ordinary group's position is set by its
    /// first enabled action, while each stochastic block receives its own group.
    ///
    /// # Parameters
    /// - `snapshot`: Shared starting observations for this actor.
    /// - `locals`: Locals evaluated before the statements.
    /// - `statements`: Checked ordered rule body.
    /// - `rng`: Tentative run stream for eligible stochastic blocks.
    ///
    /// # Returns
    /// Resolved groups in first-action order.
    ///
    /// # Errors
    /// Propagates field or expression diagnostics before the proposals are applied.
    pub(super) fn evaluate(
        snapshot: &Snapshot<'_>,
        locals: &[Observed],
        statements: &[Statement],
        rng: &mut SmallRng,
    ) -> Result<Vec<Self>> {
        let mut groups = Vec::new();
        let mut ordinary = None;
        collect(
            statements,
            snapshot,
            locals,
            rng,
            &mut groups,
            &mut ordinary,
        )?;
        Ok(groups)
    }
}

/// Walk enabled source branches in order, creating the ordinary group at its first enabled action.
///
/// # Parameters
/// - `statements`: Checked statement slice for this branch.
/// - `snapshot`: Starting observations.
/// - `locals`: Resolved observe bindings.
/// - `rng`: Tentative stream supplying eligible stochastic draws.
/// - `groups`: Proposals ordered by first enabled source action.
/// - `ordinary`: Index of the current ordinary group, allocated lazily.
///
/// # Returns
/// Appends enabled effects to their groups.
///
/// # Errors
/// Propagates a failed expression before any proposals publish.
fn collect(
    statements: &[Statement],
    snapshot: &Snapshot<'_>,
    locals: &[Observed],
    rng: &mut SmallRng,
    groups: &mut Vec<Group>,
    ordinary: &mut Option<usize>,
) -> Result<()> {
    // Keep observation failures and stochastic draws in source order.
    for statement in statements {
        match statement {
            Statement::Action(action) => {
                // Group enabled ordinary actions at the position of their first action.
                let slot = *ordinary.get_or_insert_with(|| {
                    groups.push(Group(Vec::new()));
                    groups.len() - 1
                });
                groups[slot].0.push(resolve(action, snapshot, locals)?);
            }
            Statement::When(guard, body) => {
                // Only an enabled branch resolves operands or takes random draws.
                if snapshot.eval(guard, locals)?.boolean() {
                    collect(body, snapshot, locals, rng, groups, ordinary)?;
                }
            }
            Statement::Chance(value, body) | Statement::Rate(value, body) => {
                let value = snapshot.eval(value, locals)?.number();
                // Convert rates to probability with expm1 to retain precision at short intervals.
                let probability = if matches!(statement, Statement::Rate(..)) {
                    -(-value * snapshot.program.dt).exp_m1()
                } else {
                    value
                };
                // Take one draw for each evaluated stochastic block, including probability zero.
                let draw = rng.random::<f64>();
                if (0.0..=1.0).contains(&probability) && draw < probability {
                    // Isolate a successful stochastic block from the surrounding ordinary action group.
                    collect(body, snapshot, locals, rng, groups, &mut None)?;
                }
            }
        }
    }
    Ok(())
}

/// Read a proposal's dynamic operands while the starting world is immutable. Targets remain stable
/// handles until the write phase checks their availability again.
///
/// # Parameters
/// - `action`: Statically checked rule action.
/// - `snapshot`: Original actor and field observations.
/// - `locals`: Completed local bindings.
///
/// # Returns
/// A concrete proposal without pending expression reads.
///
/// # Errors
/// Propagates observation or numeric diagnostics.
fn resolve(action: &Action, snapshot: &Snapshot<'_>, locals: &[Observed]) -> Result<Effect> {
    // Resolve values from starting observations even if a previous action writes that state.
    let eval = |expr| snapshot.eval(expr, locals);
    // Keep an absent observation as an optional ID until commit checks eligibility.
    let handle = |slot: usize| match locals[slot] {
        Observed::Handle(id) => id,
        _ => unreachable!("typed handle"),
    };
    Ok(match action {
        Action::Set { slot, value } => {
            let Observed::Value(value) = eval(value)? else {
                unreachable!("typed state value")
            };
            Effect::Set(*slot, value)
        }
        Action::Move {
            distance,
            direction,
        } => Effect::Move(eval(distance)?.number(), eval(direction)?.vector()),
        Action::Take {
            amount,
            field,
            store,
        } => Effect::Take(eval(amount)?.number(), *field, *store),
        Action::ReleaseField { amount, field } => Effect::Secrete(eval(amount)?.number(), *field),
        Action::Capture(slot) => Effect::Capture(handle(*slot)),
        Action::Create(ty) => Effect::Create(*ty),
        Action::Release(slot) => Effect::Release(handle(*slot)),
        Action::Remove(slot) => Effect::Remove(slot.map_or(Some(snapshot.cell.id), handle)),
        Action::Rupture => Effect::Rupture,
    })
}

/// Group-local patches shadow accepted edits without cloning complete grids or colonies.
struct Transaction<'a> {
    /// Earlier accepted changes against which this group checks conflicts.
    working: &'a Working,
    /// Compiled type layouts and immutable defaults for new agents.
    program: &'a Program,
    /// Original grids backing the concentration overlay.
    fields: &'a [Option<ScalarField>],
    /// Original actor supplying the stable ID and exchange location.
    actor: &'a Cell,
    /// World walls in µm, used for movement and release placement.
    bounds: [f64; 2],
    /// Completed step index assigned to staged births.
    born: u32,
    /// Replacement records and removal tombstones keyed by stable ID.
    draft: BTreeMap<u64, Option<Draft>>,
    /// Pending concentrations in µM for nodes written by this group.
    nodes: HashMap<NodeAddress, f64>,
    /// State slots written by this group, keyed by agent ID.
    written: HashSet<(u64, usize)>,
    /// First unallocated ID after any staged births.
    next_id: u64,
    /// Number of live agents including changes in this action prefix.
    alive: usize,
}

impl Transaction<'_> {
    /// Look up an agent with staged writes taking precedence. A group-local tombstone must shadow the
    /// earlier accepted generation.
    ///
    /// # Parameters
    /// - `self`: Private group journal.
    /// - `id`: Stable agent identity.
    ///
    /// # Returns
    /// The latest visible draft, if live.
    fn get(&self, id: u64) -> Option<&Draft> {
        self.draft
            .get(&id)
            .map_or_else(|| self.working.agents.get(&id), Option::as_ref)
    }

    /// Create a private copy on the first write to a surviving agent. Until acceptance, the earlier
    /// draft remains visible to other groups.
    ///
    /// # Parameters
    /// - `self`: Private group journal.
    /// - `id`: Stable agent identity.
    ///
    /// # Returns
    /// Mutable draft, or absence if the identity is dead or missing.
    fn edit(&mut self, id: u64) -> Option<&mut Draft> {
        self.draft
            .entry(id)
            .or_insert_with(|| self.working.agents.get(&id).cloned())
            .as_mut()
    }

    /// Visit live identities in stable order for placement and containment operations. Existing IDs
    /// precede IDs allocated by this group.
    ///
    /// # Parameters
    /// - `self`: Private journal overlaying earlier accepted agents.
    ///
    /// # Returns
    /// Iterator excluding all group-local removals.
    fn ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.working
            .agents
            .keys()
            .copied()
            .chain(
                self.draft
                    .keys()
                    .copied()
                    .filter(|id| !self.working.agents.contains_key(id)),
            )
            .filter(|&id| self.get(id).is_some())
    }

    /// Attempt one concrete effect against the current journal. The caller
    /// discards every staged write if any effect returns absence.
    ///
    /// # Parameters
    /// - `self`: Private journal for the current group.
    /// - `effect`: Resolved effect from the starting observation boundary.
    /// - `rng`: Placement stream private to the group.
    ///
    /// # Returns
    /// Success when the effect can be staged, or absence to reject the group.
    fn apply(&mut self, effect: Effect, rng: &mut SmallRng) -> Option<()> {
        // Even self-targeted effects need the original actor to remain alive.
        let actor = self.actor.id;
        // An earlier effect may already have removed the actor.
        self.get(actor)?;
        match effect {
            Effect::Set(slot, value) => self.set(slot, value)?,
            Effect::Move(distance, vector) => self.move_by(distance, vector)?,
            Effect::Take(amount, field, store) => {
                // Record the representable field debit before crediting the optional store.
                let taken = self.exchange(amount, field, true)?;
                if let Some(slot) = store {
                    let Value::Scalar(previous) = self.get(actor)?.state.values[slot] else {
                        return None;
                    };
                    let next = previous + taken;
                    // Reject a debit that the receiving store cannot represent at all.
                    if taken > 0.0 && next == previous {
                        return None;
                    }
                    self.set(slot, Value::Scalar(next))?;
                }
            }
            Effect::Secrete(amount, field) => {
                self.exchange(amount, field, false)?;
            }
            Effect::Capture(id) => self.capture(id?)?,
            Effect::Create(ty) => self.create(ty)?,
            Effect::Release(id) => self.release(id?, rng)?,
            Effect::Remove(id) => self.remove(id?)?,
            Effect::Rupture => {
                // Snapshot direct contents before changing any ownership edge.
                let contents: Vec<_> = self
                    .ids()
                    .filter(|&id| self.get(id).and_then(|entry| entry.state.parent) == Some(actor))
                    .collect();
                for id in contents {
                    self.release(id, rng)?;
                }
                // Remove the host only after every direct child was released successfully.
                self.remove(actor)?;
            }
        }
        Some(())
    }

    /// Stage a state write with first-write precedence. Reject invalid scalar values before
    /// publishing them to any later group.
    ///
    /// # Parameters
    /// - `self`: Private journal tracking accepted and group-local writes.
    /// - `slot`: Actor state slot from its compiled type.
    /// - `value`: Proposed value in canonical units.
    ///
    /// # Returns
    /// Success if the slot can be written without conflict.
    fn set(&mut self, slot: usize, value: Value) -> Option<()> {
        let id = self.actor.id;
        // Reject the group if either this group or an earlier accepted group already wrote the slot.
        if self.working.written.contains(&(id, slot)) || !self.written.insert((id, slot)) {
            return None;
        }
        let definition = &self.program.definitions.types[self.program.ty(self.actor)].state[slot];
        // Amount stores cannot borrow material from a negative balance.
        if let Value::Scalar(value) = value
            && (!value.is_finite()
                || (definition.value_type == ValueType::Scalar(Dimension::AMOUNT) && value < 0.0))
        {
            // The whole group is still private, including any field debit.
            return None;
        }
        // Write only to the private actor draft until the group commits.
        self.edit(id)?.state.values[slot] = value;
        Some(())
    }

    /// Apply a directed displacement with a robust normalization of the direction. The later contact
    /// phase applies the configured sphere policy.
    ///
    /// # Parameters
    /// - `self`: Journal owning the actor draft.
    /// - `distance`: Nonnegative travel length in µm.
    /// - `vector`: Dimensionless direction, a zero vector is a no-op.
    ///
    /// # Returns
    /// Success for an admissible move by a free, active agent.
    fn move_by(&mut self, distance: f64, vector: [f64; 3]) -> Option<()> {
        let [lo, hi] = self.bounds;
        let draft = self.edit(self.actor.id)?;
        // Reject world movement for arrested or contained actors.
        if draft.cell.arrested || draft.state.parent.is_some() || distance < 0.0 {
            return None;
        }
        // Scale before taking a norm to avoid overflow and preserve tiny directions.
        let scale = vector.into_iter().map(f64::abs).fold(0.0, f64::max);
        // Treat a truly zero direction as a successful no-op.
        if scale == 0.0 {
            return Some(());
        }
        let direction = vector.map(|value| value / scale);
        let norm = direction
            .into_iter()
            .map(|value| value * value)
            .sum::<f64>()
            .sqrt();
        // Clamp the center now and leave full-sphere confinement to mechanics.
        for (coordinate, direction) in draft.cell.position_um.iter_mut().zip(direction) {
            *coordinate = (*coordinate + (direction / norm) * distance).clamp(lo, hi);
        }
        Some(())
    }

    /// Plan one amount exchange using actual representable concentration change at a writable node.
    ///
    /// # Parameters
    /// - `self`: Private transaction with existing pending node writes.
    /// - `amount`: Requested amount in fmol.
    /// - `slot`: Resolved scalar field index.
    /// - `uptake`: Whether to withdraw from the node.
    ///
    /// # Returns
    /// Actual amount transferred, or absence when the exchange is rejected.
    fn exchange(&mut self, amount: f64, slot: usize, uptake: bool) -> Option<f64> {
        // The direction is carried separately from the amount.
        if amount < 0.0 {
            // Reject the entire group instead of reversing its transfer.
            return None;
        }
        // An unavailable grid invalidates the transfer.
        let grid = self.fields.get(slot)?.as_ref()?;
        // Sample at the original actor center so a staged move cannot redirect the debit.
        let address = grid.exchange_node(self.actor.position_um)?;
        // A lattice index is meaningful only in its associated field slot.
        let key = (slot, address);
        // The exchange volume is a cube with the field's node spacing.
        let spacing = grid.geometry().1;
        // One µM in one µm³ corresponds to 10⁻⁶ fmol.
        let node_amount = 1e-6 * spacing.powi(3);
        let current = self
            // Read a preceding action in the group first.
            .nodes
            .get(&key)
            // Fall back to the value accepted by preceding groups.
            .or_else(|| self.working.nodes.get(&key))
            .copied()
            // Untouched nodes retain their starting concentration.
            .unwrap_or_else(|| grid.exchange_value(address));
        // Convert fmol into the concentration delta in µM.
        let increment = amount / node_amount;
        let mut next = if uptake {
            // Available supply limits a withdrawal.
            (current - increment).max(0.0)
        } else {
            // Deposits are checked against the solver's finite range below.
            current + increment
        };
        if uptake && (current - next) * node_amount > amount {
            // A rounded debit must never withdraw more than requested.
            next = next.next_up().min(current);
        }
        let debit = if uptake {
            // Convert the actual representable concentration decrement back to fmol.
            (current - next) * node_amount
        } else {
            // Deposits do not debit a node.
            0.0
        };
        // Leave numerical headroom for gradients across sub-micrometer cells.
        let ceiling = MAX_AUTHORED_CONCENTRATION * spacing.min(1.0);
        if debit > amount || !(0.0..=ceiling).contains(&next) {
            // A nonrepresentable transfer must not leak a field patch.
            return None;
        }
        // Later actions in this group see the new tentative concentration.
        self.nodes.insert(key, next);
        // Credit the representable debit. Sub-ULP withdrawals cannot create a stored amount.
        Some(if uptake { debit } else { amount })
    }

    /// Change ownership only if both handles still share a compartment. This rechecks a stale
    /// proposal against the writes accepted so far.
    ///
    /// # Parameters
    /// - `self`: Journal with the current actor and target drafts.
    /// - `id`: Stable identity proposed for capture.
    ///
    /// # Returns
    /// Success if a direct containment edge can be staged.
    fn capture(&mut self, id: u64) -> Option<()> {
        let actor = self.actor.id;
        let target = self.get(id)?;
        // Both objects must still occupy the same compartment selected during observation.
        if id == actor || target.state.parent != self.get(actor)?.state.parent {
            return None;
        }
        self.edit(id)?.state.parent = Some(actor);
        Some(())
    }

    /// Allocate and stage a new contained agent using its compiled defaults. The ID and event become
    /// visible only on commit.
    ///
    /// # Parameters
    /// - `self`: Journal owning the tentative ID allocator.
    /// - `ty`: Index of the concrete type with an internal creation slot.
    ///
    /// # Returns
    /// Success if creation is bound and an ID is available.
    fn create(&mut self, ty: usize) -> Option<()> {
        // Only concrete types with a compiled creation slot can enter storage.
        let slot = self.program.creation_slots.get(ty).copied().flatten()?;
        let id = self.next_id;
        // Reject overflow before inserting a draft with a reusable identity.
        self.next_id = id.checked_add(1)?;
        let cell = Cell {
            id,
            population: PopulationId::from_index(slot),
            position_um: self.actor.position_um,
            arrested: false,
            volume_um3: sphere_volume(self.program.diameters[ty]),
        };
        self.draft.insert(
            id,
            Some(Draft {
                cell,
                state: self.program.initial(ty, self.born, Some(self.actor.id)),
            }),
        );
        // Include created agents in the group-prefix capacity guard.
        self.alive += 1;
        Some(())
    }

    /// Transfer a direct child to its parent's compartment. World release requires seeded
    /// collision-free placement, while nested release inherits the host coordinates.
    ///
    /// # Parameters
    /// - `self`: Journal owning current containment and occupied positions.
    /// - `id`: Stable identity proposed for release.
    /// - `rng`: Group-local placement stream.
    ///
    /// # Returns
    /// Success if ownership and placement can be staged.
    fn release(&mut self, id: u64, rng: &mut SmallRng) -> Option<()> {
        let actor = self.get(self.actor.id)?;
        // Only direct contents of the current actor can be released.
        let target = self.get(id)?;
        if target.state.parent != Some(actor.cell.id) {
            return None;
        }
        let parent = actor.state.parent;
        // A release to the world requires placement. An internal release keeps host coordinates.
        let position = if parent.is_none() {
            self.release_position(actor, &target.cell, rng)?
        } else {
            actor.cell.position_um
        };
        let draft = self.edit(id)?;
        draft.state.parent = parent;
        // Queue an observation for the next step after the new ownership is published.
        draft.state.events.push(Lifecycle::Release);
        draft.cell.position_um = position;
        Some(())
    }

    /// Try a bounded seeded shell around the host so crowded release can reject without partial
    /// geometry changes.
    ///
    /// # Parameters
    /// - `self`: Private transaction supplying the currently occupied world.
    /// - `host`: Immediate world container.
    /// - `cell`: Contained cell whose radius controls wall and clearance checks.
    /// - `rng`: Transaction-local seeded stream.
    ///
    /// # Returns
    /// A collision-free center in µm, if found within the attempt budget.
    fn release_position(&self, host: &Draft, cell: &Cell, rng: &mut SmallRng) -> Option<[f64; 3]> {
        let radius = cell.diameter_um() / 2.0;
        // Start the candidate shell at the minimum center separation of the two spheres.
        let shell = host.cell.diameter_um() / 2.0 + radius;
        let [lo, hi] = self.bounds;
        // Take the first valid candidate and bound draws on crowded placements.
        (0..RELEASE_ATTEMPTS).find_map(|_| {
            let offset = sample_ball(rng);
            let length = offset.norm();
            // Reject a zero vector because it cannot define a shell direction.
            if length == 0.0 {
                return None;
            }
            let center = std::array::from_fn(|axis| {
                host.cell.position_um[axis] + offset[axis] / length * (shell + radius * length)
            });
            // Require full-sphere clearance from all six walls.
            let fits = center
                .iter()
                .all(|&value| (lo + radius..=hi - radius).contains(&value));
            if fits
                && self
                    .ids()
                    .filter_map(|id| self.get(id))
                    .filter(|draft| draft.state.parent.is_none())
                    .all(|other| {
                        distance_squared(center, other.cell.position_um)
                            >= (radius + other.cell.diameter_um() / 2.0).powi(2)
                    })
            {
                Some(center)
            } else {
                None
            }
        })
    }

    /// Stage recursive deletion without reusing IDs. Walk ownership after earlier actions in this
    /// group.
    ///
    /// # Parameters
    /// - `self`: Private transaction supplying current containment.
    /// - `id`: Root of the subtree to discard.
    ///
    /// # Returns
    /// Success if the root is live and its descendants were staged for removal.
    fn remove(&mut self, id: u64) -> Option<()> {
        self.get(id)?;
        // Resolve the subtree before adding tombstones that would interrupt ownership walks.
        let descendants: Vec<_> = self
            .ids()
            .filter(|&candidate| {
                let mut next = Some(candidate);
                while let Some(parent) = next {
                    if parent == id {
                        return true;
                    }
                    next = self.get(parent).and_then(|agent| agent.state.parent);
                }
                false
            })
            .collect();
        // Free capacity for later actions while retaining the consumed stable identities.
        self.alive -= descendants.len();
        for target in descendants {
            self.draft.insert(target, None);
        }
        Some(())
    }
}
