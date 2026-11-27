//! Maintain accepted agent and field drafts for a single authored transition.
//!
//! The scheduler can read the accepted generation before publishing it to the world.
//! Each proposed group merges into this generation only after its transaction succeeds.

// Keep group-local mutations and acceptance in the same module.
mod transaction;

// Share compiled layouts and native fate projection with the scheduler.
use super::{AgentState, Program, dead_agents};
// Stage native exchange against the same grids and drafts as authored actions.
use crate::{
    Cell, ScalarField,
    behavior::{CellState, Rules},
    state::agent::Agents,
};
// Keep accepted cells in stable ID order and index writes by their exact destination.
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// Per-node exchange address. Array coordinates have the same meaning as in ScalarField.
type NodeAddress = (usize, [usize; 3]);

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
