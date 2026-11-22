//! Bind authored rules to the numerical engine and archive their observable state.
//! Generated agents have a rule slot per creatable type, independent of founder membership.

use serde::Serialize;
use somasim_core::World;
use somasim_model::rules::{Action, Statement, Value};
use somasim_validator::ValidatedModel;
use std::collections::{BTreeMap, BTreeSet};

/// Return directly creatable types in declaration order.
pub(crate) fn creation_types(model: &ValidatedModel) -> Vec<usize> {
    fn visit(statements: &[Statement], types: &mut BTreeSet<usize>) {
        for statement in statements {
            match statement {
                Statement::Action(Action::Create(ty)) => {
                    types.insert(*ty);
                }
                Statement::When(_, body)
                | Statement::Chance(_, body)
                | Statement::Rate(_, body) => visit(body, types),
                Statement::Action(_) => {}
            }
        }
    }
    let mut types = BTreeSet::new();
    for ty in &model.rules.types {
        for rule in &ty.rules {
            visit(&rule.statements, &mut types);
        }
    }
    types.into_iter().collect()
}

/// Display labels follow the same slot order as the resolved execution rules.
pub(crate) fn population_names(model: &ValidatedModel) -> Vec<String> {
    model
        .cells
        .populations
        .iter()
        .map(|population| population.id.clone())
        .chain(
            creation_types(model)
                .into_iter()
                .map(|index| format!("_created_{}", model.cells.types[index].id)),
        )
        .collect()
}

/// Snapshot metadata distinguishes contained agents without drawing them as free spheres.
#[derive(Debug, serde::Deserialize, Serialize)]
pub struct AgentDetails {
    pub id: u64,
    pub agent_type: String,
    pub population: Option<usize>,
    pub container: Option<u64>,
    pub state: BTreeMap<String, serde_json::Value>,
}

/// Save authored state alongside sampled world geometry at the same completed boundary.
pub(crate) fn sample(world: &World, model: &ValidatedModel) -> Vec<AgentDetails> {
    if model.rules.types.is_empty() {
        return Vec::new();
    }
    world
        .cells()
        .iter()
        .map(|cell| {
            let ty = &model.rules.types[world.agent_type(cell.id).expect("bound type")];
            let state = ty
                .state
                .iter()
                .zip(world.agent_state(cell.id).expect("committed state"))
                .map(|(entry, &value)| {
                    (
                        entry.name.clone(),
                        match value {
                            Value::Scalar(value) => serde_json::json!(value),
                            Value::Bool(value) => serde_json::json!(value),
                            Value::Vector(value) => serde_json::json!(value),
                        },
                    )
                })
                .collect();
            AgentDetails {
                id: cell.id,
                agent_type: ty.id.clone(),
                population: (cell.population.index() < model.cells.populations.len())
                    .then_some(cell.population.index()),
                container: world.agent_container(cell.id),
                state,
            }
        })
        .collect()
}
