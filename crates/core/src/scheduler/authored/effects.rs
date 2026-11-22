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

#[derive(Clone)]
pub(super) struct Draft {
    pub cell: Cell,
    pub state: AgentState,
}

/// Tentative generation and exchanges for a single step.
pub(super) struct Working {
    pub agents: BTreeMap<u64, Draft>,
    pub nodes: HashMap<NodeAddress, f64>,
    pub next_id: u64,
    dead: BTreeSet<u64>,
    written: HashSet<(u64, usize)>,
}

impl Working {
    pub(super) fn new(agents: &Agents, program: &Program, states: &[CellState]) -> Self {
        let dead = dead_agents(&agents.cells, states, program);
        let drafts = agents
            .cells
            .iter()
            .zip(states)
            .filter_map(|(cell, state)| {
                if dead.contains(&cell.id) {
                    return None;
                }
                let mut draft = Draft {
                    cell: cell.clone(),
                    state: program.live[&cell.id].clone(),
                };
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

    /// A field death gets its final fixed exchanges, including when rules are enabled.
    pub(super) fn exchanges(&self, program: &Program, id: u64, state: CellState) -> bool {
        if state == CellState::Killed {
            return false;
        }
        if state == CellState::Dead {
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

    /// Identify built-in deaths before considering authored proposals.
    pub(super) fn died_before_rules(&self, id: u64) -> bool {
        self.dead.contains(&id)
    }

    /// Stage a fixed-rule withdrawal and deposit into the same node overlay used by authored transfers.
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
        for behavior in &rules[cell.population.index()].field_rules {
            let exchange = behavior.exchange;
            let slot = exchange.field.0;
            let field = fields[slot].as_ref().expect("validated field");
            let Some(node) = field.exchange_node(cell.position_um) else {
                continue;
            };
            let value = self
                .nodes
                .entry((slot, node))
                .or_insert_with(|| field.exchange_value(node));
            *value = (*value - exchange.uptake).max(0.0) + exchange.secretion;
        }
    }

    /// Accept a group only if every target and write remains valid in the working generation.
    /// Keep one group in a private journal until all of its actions fit the tentative world.
    ///
    /// # Parameters
    /// - `self`: Tentative generation and accepted writes.
    /// - `group`: Resolved action proposals from one invocation.
    /// - `program`: Program providing type and state layouts.
    /// - `fields`: Immutable starting grids.
    /// - `actor`: Actor from the original observation boundary.
    /// - `bounds`: Cubic walls in µm.
    /// - `born`: Step index of any created agents.
    /// - `rng`: Tentative stream, updated for accepted placement.
    ///
    /// # Returns
    /// Accepts the whole group or discards its edits on an invalid action.
    ///
    /// # Errors
    /// Returns a capacity diagnostic when an action prefix exceeds the live limit.
    pub(super) fn apply(
        &mut self,
        group: Group,
        program: &Program,
        fields: &[Option<ScalarField>],
        actor: &Cell,
        bounds: [f64; 2],
        born: u32,
        rng: &mut SmallRng,
    ) -> Result<()> {
        if group.0.is_empty() || !self.agents.contains_key(&actor.id) {
            return Ok(());
        }
        let mut trial = rng.clone();
        let mut context = Transaction {
            working: self,
            program,
            fields,
            actor,
            bounds,
            born,
            draft: BTreeMap::new(),
            nodes: HashMap::new(),
            written: HashSet::new(),
            next_id: self.next_id,
            alive: self.agents.len(),
        };
        for effect in group.0 {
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
        let Transaction {
            draft,
            nodes,
            written,
            next_id,
            ..
        } = context;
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
        self.nodes.extend(nodes);
        self.written.extend(written);
        self.next_id = next_id;
        *rng = trial;
        Ok(())
    }

    /// Resolve environmental coordinates after mechanics moved the top-level host.
    pub(super) fn sync_positions(&mut self) {
        // Position writes are separated from the ownership walk to keep it read-only.
        let positions: Vec<_> = self
            .agents
            .iter()
            .filter_map(|(&id, agent)| {
                let mut current = agent.state.parent?;
                while let Some(parent) = self.agents[&current].state.parent {
                    current = parent;
                }
                Some((id, self.agents[&current].cell.position_um))
            })
            .collect();
        for (id, position) in positions {
            self.agents.get_mut(&id).unwrap().cell.position_um = position;
        }
    }
}

/// An atomic proposal. Stochastic draws choose groups before the mutable overlay is consulted.
pub(super) struct Group(Vec<Effect>);

enum Effect {
    Set(usize, Value),
    Move(f64, [f64; 3]),
    Take(f64, usize, Option<usize>),
    Secrete(f64, usize),
    Capture(Option<u64>),
    Create(usize),
    Release(Option<u64>),
    Remove(Option<u64>),
    Rupture,
}

impl Group {
    /// Observe guards and values against the starting state. The ordinary group's
    /// order is set by its first enabled action; stochastic blocks get their own group.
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
    for statement in statements {
        match statement {
            Statement::Action(action) => {
                let slot = *ordinary.get_or_insert_with(|| {
                    groups.push(Group(Vec::new()));
                    groups.len() - 1
                });
                groups[slot].0.push(resolve(action, snapshot, locals)?);
            }
            Statement::When(guard, body) => {
                if snapshot.eval(guard, locals)?.boolean() {
                    collect(body, snapshot, locals, rng, groups, ordinary)?;
                }
            }
            Statement::Chance(value, body) | Statement::Rate(value, body) => {
                let value = snapshot.eval(value, locals)?.number();
                let probability = if matches!(statement, Statement::Rate(..)) {
                    -(-value * snapshot.program.dt).exp_m1()
                } else {
                    value
                };
                let draw = rng.random::<f64>();
                if (0.0..=1.0).contains(&probability) && draw < probability {
                    collect(body, snapshot, locals, rng, groups, &mut None)?;
                }
            }
        }
    }
    Ok(())
}

fn resolve(action: &Action, snapshot: &Snapshot<'_>, locals: &[Observed]) -> Result<Effect> {
    let eval = |expr| snapshot.eval(expr, locals);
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
    working: &'a Working,
    program: &'a Program,
    fields: &'a [Option<ScalarField>],
    actor: &'a Cell,
    bounds: [f64; 2],
    born: u32,
    draft: BTreeMap<u64, Option<Draft>>,
    nodes: HashMap<NodeAddress, f64>,
    written: HashSet<(u64, usize)>,
    next_id: u64,
    alive: usize,
}

impl Transaction<'_> {
    fn get(&self, id: u64) -> Option<&Draft> {
        self.draft
            .get(&id)
            .map_or_else(|| self.working.agents.get(&id), Option::as_ref)
    }

    fn edit(&mut self, id: u64) -> Option<&mut Draft> {
        self.draft
            .entry(id)
            .or_insert_with(|| self.working.agents.get(&id).cloned())
            .as_mut()
    }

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

    fn apply(&mut self, effect: Effect, rng: &mut SmallRng) -> Option<()> {
        let actor = self.actor.id;
        self.get(actor)?;
        match effect {
            Effect::Set(slot, value) => self.set(slot, value)?,
            Effect::Move(distance, vector) => self.move_by(distance, vector)?,
            Effect::Take(amount, field, store) => {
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
                let contents: Vec<_> = self
                    .ids()
                    .filter(|&id| self.get(id).and_then(|entry| entry.state.parent) == Some(actor))
                    .collect();
                for id in contents {
                    self.release(id, rng)?;
                }
                self.remove(actor)?;
            }
        }
        Some(())
    }

    fn set(&mut self, slot: usize, value: Value) -> Option<()> {
        let id = self.actor.id;
        if self.working.written.contains(&(id, slot)) || !self.written.insert((id, slot)) {
            return None;
        }
        let definition = &self.program.definitions.types[self.program.ty(self.actor)].state[slot];
        if let Value::Scalar(value) = value {
            if !value.is_finite()
                || (definition.value_type == ValueType::Scalar(Dimension::AMOUNT) && value < 0.0)
            {
                return None;
            }
        }
        self.edit(id)?.state.values[slot] = value;
        Some(())
    }

    fn move_by(&mut self, distance: f64, vector: [f64; 3]) -> Option<()> {
        let [lo, hi] = self.bounds;
        let draft = self.edit(self.actor.id)?;
        if draft.cell.arrested || draft.state.parent.is_some() || distance < 0.0 {
            return None;
        }
        let scale = vector.into_iter().map(f64::abs).fold(0.0, f64::max);
        if scale == 0.0 {
            return Some(());
        }
        let direction = vector.map(|value| value / scale);
        let norm = direction
            .into_iter()
            .map(|value| value * value)
            .sum::<f64>()
            .sqrt();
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
        if amount < 0.0 {
            return None;
        }
        let grid = self.fields.get(slot)?.as_ref()?;
        let address = grid.exchange_node(self.actor.position_um)?;
        let key = (slot, address);
        let spacing = grid.geometry().1;
        let node_amount = 1e-6 * spacing.powi(3);
        let current = self
            .nodes
            .get(&key)
            .or_else(|| self.working.nodes.get(&key))
            .copied()
            .unwrap_or_else(|| grid.exchange_value(address));
        let increment = amount / node_amount;
        let mut next = if uptake {
            (current - increment).max(0.0)
        } else {
            current + increment
        };
        if uptake && (current - next) * node_amount > amount {
            // A rounded debit must never withdraw more than requested.
            next = next.next_up().min(current);
        }
        let debit = if uptake {
            (current - next) * node_amount
        } else {
            0.0
        };
        let ceiling = MAX_AUTHORED_CONCENTRATION * spacing.min(1.0);
        if debit > amount || !(0.0..=ceiling).contains(&next) {
            return None;
        }
        self.nodes.insert(key, next);
        // Credit the representable debit. Sub-ULP withdrawals cannot create a stored amount.
        Some(if uptake { debit } else { amount })
    }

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

    fn create(&mut self, ty: usize) -> Option<()> {
        let slot = self.program.creation_slots.get(ty).copied().flatten()?;
        let id = self.next_id;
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
        self.alive += 1;
        Some(())
    }

    fn release(&mut self, id: u64, rng: &mut SmallRng) -> Option<()> {
        let actor = self.get(self.actor.id)?;
        let target = self.get(id)?;
        if target.state.parent != Some(actor.cell.id) {
            return None;
        }
        let parent = actor.state.parent;
        let position = if parent.is_none() {
            self.release_position(actor, &target.cell, rng)?
        } else {
            actor.cell.position_um
        };
        let draft = self.edit(id)?;
        draft.state.parent = parent;
        draft.state.events.push(Lifecycle::Release);
        draft.cell.position_um = position;
        Some(())
    }

    /// Try a bounded seeded shell around the host so crowded release can reject without partial geometry changes.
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
        let shell = host.cell.diameter_um() / 2.0 + radius;
        let [lo, hi] = self.bounds;
        (0..RELEASE_ATTEMPTS).find_map(|_| {
            let offset = sample_ball(rng);
            let length = offset.norm();
            if length == 0.0 {
                return None;
            }
            let center = std::array::from_fn(|axis| {
                host.cell.position_um[axis] + offset[axis] / length * (shell + radius * length)
            });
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

    /// Stage recursive deletion without reusing IDs. Walk ownership after earlier actions in this group.
    ///
    /// # Parameters
    /// - `self`: Private transaction supplying current containment.
    /// - `id`: Root of the subtree to discard.
    ///
    /// # Returns
    /// Success if the root is live and its descendants were staged for removal.
    fn remove(&mut self, id: u64) -> Option<()> {
        self.get(id)?;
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
        self.alive -= descendants.len();
        for target in descendants {
            self.draft.insert(target, None);
        }
        Some(())
    }
}
