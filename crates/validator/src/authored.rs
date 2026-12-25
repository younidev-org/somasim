//! Check authored model invariants at the shared boundary before the core receives slot indices.

use anyhow::{Result, ensure};
use somasim_core::{diagnostic::DiagnosticCode, limits::MIN_INTERACTION_RADIUS_UM};
use somasim_model::{
    Cells, CountScope, CountTarget, MeasurementKind, Model,
    rules::{
        Action, AgentKind, AgentType, BinaryOp, Dimension, Expr, RuleProgram, Statement, UnaryOp,
        Value, ValueType,
    },
};
use std::collections::HashSet;

/// Verify the authored table, initializer domains, and extended native behaviors.
///
/// # Parameters
/// - `program`: Flattened type table in native slot order, or the empty legacy table.
/// - `cells`: Native type records and named founder groups.
/// - `fields`: Number of resolved scalar fields available to the program.
/// - `width`: Cubic domain width in µm.
///
/// # Returns
/// Success when native and authored records can share the same construction path.
///
/// # Errors
/// An invalid type slot, population, state value, or built-in behavior is rejected.
pub(super) fn validate(
    program: &RuleProgram,
    cells: &Cells,
    fields: usize,
    width: f64,
) -> Result<()> {
    if program.types.is_empty() {
        return Ok(());
    }
    let types = &program.types;
    ensure!(
        types.len() == cells.types.len(),
        DiagnosticCode::InvalidRuleValue.error(format_args!(
            "rules.types: expected {} native type slots, got {}",
            cells.types.len(),
            types.len()
        ))
    );
    for (slot, (ty, native)) in types.iter().zip(&cells.types).enumerate() {
        let path = format!("rules.types[{}]", ty.id);
        ensure!(
            ty.id == native.id,
            DiagnosticCode::InvalidRuleValue.error(format_args!(
                "{path}: slot {slot} names type {}, expected {}",
                ty.id, native.id
            ))
        );
        let valid_parent = ty.parent.is_none_or(|parent| {
            types.get(parent).is_some_and(|ancestor| {
                ty.kind == AgentKind::Cell || ancestor.kind == AgentKind::Agent
            })
        });
        ensure!(
            valid_parent,
            DiagnosticCode::InvalidRuleValue.error(format_args!(
                "{path}.parent: incompatible or unknown type slot {:?}",
                ty.parent
            ))
        );
        // A lowered child retains the inherited slots because compiled expressions index them.
        if let Some(parent) = ty.parent {
            for (index, inherited) in types[parent].state.iter().enumerate() {
                ensure!(
                    ty.state
                        .get(index)
                        .is_some_and(|state| state.name == inherited.name
                            && state.value_type == inherited.value_type),
                    DiagnosticCode::InvalidRuleValue.error(format_args!(
                        "{path}.state[{index}]: expected inherited slot {} of type {:?}",
                        inherited.name, inherited.value_type
                    ))
                );
            }
        }
        if ty.kind == AgentKind::Agent {
            ensure!(
                native.growth_um3_per_min == 0.0
                    && native.divide_at_um.is_none()
                    && native.division.is_none()
                    && native.chemotaxis.is_none()
                    && native.oxygen.is_none()
                    && native.field_rules.is_empty()
                    && native.interaction.is_none()
                    && ty.interaction.is_none()
                    && ty.division_transition.is_none()
                    && ty.field_hazards.is_empty(),
                DiagnosticCode::InvalidRuleValue.error(format_args!(
                    "{path}: AGENT cannot use native CELL behaviors"
                ))
            );
        }
        let mut state_names = HashSet::new();
        for state in &ty.state {
            let state_path = format!("{path}.state[{}]", state.name);
            super::unique(&mut state_names, &state.name, &state_path)?;
            let valid = match (state.value_type, state.initial) {
                (ValueType::Scalar(dimension), Value::Scalar(value)) => {
                    value.is_finite() && (dimension != Dimension::AMOUNT || value >= 0.0)
                }
                (ValueType::Enum { variants, .. }, Value::Scalar(value)) => {
                    value >= 0.0 && value.fract() == 0.0 && value < variants as f64
                }
                (ValueType::Bool, Value::Bool(_)) => true,
                (ValueType::Vector, Value::Vector(value)) => {
                    value.iter().all(|number| number.is_finite())
                }
                _ => false,
            };
            ensure!(
                valid,
                DiagnosticCode::InvalidRuleValue.error(format_args!(
                    "{state_path}: invalid initial value {:?} for {:?}",
                    state.initial, state.value_type
                ))
            );
        }
        rules(ty, program, fields, &path)?;
        let mut hazard_fields = HashSet::new();
        for hazard in &ty.field_hazards {
            ensure!(
                hazard.field < fields && hazard_fields.insert(hazard.field)
                    && hazard.sensitivity.is_finite() && hazard.sensitivity >= 0.0,
                DiagnosticCode::InvalidFieldRule.error(format_args!(
                    "{path}.field_hazards: expected a unique declared field and a nonnegative finite sensitivity, got field slot {}, {} per µM per minute",
                    hazard.field, hazard.sensitivity
                ))
            );
        }
        if let Some(rule) = &ty.interaction {
            let rule_path = format!("{path}.interaction");
            ensure!(
                native.interaction.is_none() && (MIN_INTERACTION_RADIUS_UM..=width).contains(&rule.radius_um)
                    && (0.0..=1.0).contains(&rule.kill_probability),
                DiagnosticCode::InvalidInteraction.error(format_args!(
                    "{rule_path}: expected one interaction, radius within {MIN_INTERACTION_RADIUS_UM}..={width} µm and probability within 0..=1, got {} µm and {}",
                    rule.radius_um, rule.kill_probability
                ))
            );
            let mut unique_targets = HashSet::new();
            ensure!(
                !rule.target_types.is_empty()
                    && rule
                        .target_types
                        .iter()
                        .all(|&slot| slot < types.len() && unique_targets.insert(slot)),
                DiagnosticCode::InvalidInteraction.error(format_args!(
                    "{rule_path}.target_types: expected distinct declared type slots, got {:?}",
                    rule.target_types
                ))
            );
            if let Some(modulation) = rule.modulation {
                ensure!(
                    modulation.field < fields && modulation.gain.is_finite() && modulation.gain >= 0.0
                        && modulation.max_multiplier.is_finite() && modulation.max_multiplier >= 1.0,
                    DiagnosticCode::InvalidInteraction.error(format_args!(
                        "{rule_path}.modulation: invalid field slot {}, gain {} per µM or maximum multiplier {}",
                        modulation.field, modulation.gain, modulation.max_multiplier
                    ))
                );
            }
        }
        if let Some(transition) = ty.division_transition {
            let path = format!("{path}.division_transition");
            ensure!(
                native.divide_at_um.is_some() && (0.0..=1.0).contains(&transition.probability),
                DiagnosticCode::InvalidDivision.error(format_args!(
                    "{path}: expected a division threshold and probability within 0..=1, got {:?} µm and {}",
                    native.divide_at_um, transition.probability
                ))
            );
            let target = types
                .get(transition.daughter_type)
                .filter(|target| !target.is_abstract && target.kind == AgentKind::Cell)
                .ok_or_else(|| {
                    DiagnosticCode::InvalidDivision.error(format_args!(
                        "{path}.daughter_type: expected a concrete CELL, got slot {}",
                        transition.daughter_type
                    ))
                })?;
            let populations = cells
                .populations
                .iter()
                .filter(|population| population.cell_type == target.id)
                .count();
            ensure!(
                populations == 1,
                DiagnosticCode::InvalidDivision.error(format_args!(
                    "{path}.daughter_type: {} must have exactly one population, found {populations}", target.id
                ))
            );
            division_layout(ty, target, &path)?;
        }
    }

    // Every parent must already be a valid slot before traversing the graph.
    let mut visited = vec![false; types.len()];
    let mut chain = HashSet::new();
    for start in 0..types.len() {
        let mut current = Some(start);
        while let Some(slot) = current.filter(|&slot| !visited[slot]) {
            ensure!(
                chain.insert(slot),
                DiagnosticCode::InvalidRuleValue.error(format_args!(
                    "rules.types[{}].parent: inheritance cycle",
                    types[slot].id
                ))
            );
            current = types[slot].parent;
        }
        for slot in chain.drain() {
            visited[slot] = true;
        }
    }
    for population in &cells.populations {
        ensure!(
            !types
                .iter()
                .any(|ty| ty.id == population.cell_type && ty.is_abstract),
            DiagnosticCode::InvalidPopulation.error(format_args!(
                "cells.populations[{}].cell_type: cannot instantiate abstract type {}",
                population.id, population.cell_type
            ))
        );
    }
    Ok(())
}

/// Ensure division can copy shared values and conserve all parent stores.
///
/// # Parameters
/// - `parent`: Retained parent's flattened state layout.
/// - `daughter`: Destination type's flattened state layout.
/// - `path`: Source-independent declaration path for diagnostics.
///
/// # Returns
/// Success when shared slots have identical types and all amount stores are shared.
///
/// # Errors
/// Rejects incompatible state types or a destination missing a parent's store.
fn division_layout(parent: &AgentType, daughter: &AgentType, path: &str) -> Result<()> {
    for state in &parent.state {
        if let Some(child) = daughter.state.iter().find(|child| child.name == state.name) {
            ensure!(
                state.value_type == child.value_type,
                DiagnosticCode::InvalidDivision.error(format_args!(
                    "{path}: daughter type {} changes state {} from {:?} to {:?}",
                    daughter.id, state.name, state.value_type, child.value_type
                ))
            );
        } else {
            ensure!(
                state.value_type != ValueType::Scalar(Dimension::AMOUNT),
                DiagnosticCode::InvalidDivision.error(format_args!(
                    "{path}: daughter type {} drops amount-valued state {}",
                    daughter.id, state.name
                ))
            );
        }
    }
    Ok(())
}

/// Runtime value categories encoded by resolved instructions. Exact physical
/// dimensions remain in state layouts and are checked before lowering.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Number,
    Bool,
    Vector,
    Handle,
}

impl From<ValueType> for Kind {
    fn from(ty: ValueType) -> Self {
        match ty {
            ValueType::Scalar(_) | ValueType::Enum { .. } => Self::Number,
            ValueType::Bool => Self::Bool,
            ValueType::Vector => Self::Vector,
            ValueType::Agent => Self::Handle,
        }
    }
}

struct Layout<'a> {
    types: &'a [AgentType],
    actor: &'a AgentType,
    fields: usize,
    controls: &'a std::collections::BTreeMap<String, f64>,
    locals: Vec<Kind>,
}

impl Layout<'_> {
    /// Check that the instruction reads valid slots of the required runtime kind.
    fn expression(&self, expr: &Expr, depth: usize) -> Option<Kind> {
        use Kind::*;
        if depth >= 256 {
            return None;
        }
        let next = |expr| self.expression(expr, depth + 1);
        Some(match expr {
            Expr::Literal(Value::Scalar(value)) if value.is_finite() => Number,
            Expr::Literal(Value::Bool(_)) => Bool,
            Expr::Literal(Value::Vector(value)) if value.iter().all(|part| part.is_finite()) => {
                Vector
            }
            Expr::Literal(_) => return None,
            Expr::Age | Expr::TimeStep => Number,
            Expr::Control(name) if self.controls.contains_key(name) => Number,
            Expr::State(slot) => self.actor.state.get(*slot)?.value_type.into(),
            Expr::Local(slot) => *self.locals.get(*slot)?,
            Expr::Field(slot) if *slot < self.fields => Number,
            Expr::Gradient(slot) if *slot < self.fields => Vector,
            Expr::Nearest(types, radius)
                if !types.is_empty()
                    && types.iter().all(|&slot| slot < self.types.len())
                    && next(radius)? == Number =>
            {
                Handle
            }
            Expr::Contained(slot) if *slot < self.types.len() => Handle,
            Expr::Inside(slot) if slot.is_none_or(|slot| slot < self.types.len()) => Bool,
            Expr::Exists(expr) if next(expr)? == Handle => Bool,
            Expr::Unary(UnaryOp::Negate, expr) if next(expr)? == Number => Number,
            Expr::Unary(UnaryOp::Not, expr) if next(expr)? == Bool => Bool,
            Expr::Vector(parts) if parts.iter().all(|part| next(part) == Some(Number)) => Vector,
            Expr::Binary(op, left, right) => {
                use BinaryOp::*;
                match (op, next(left)?, next(right)?) {
                    (Add | Subtract | Multiply | Divide | Min, Number, Number) => Number,
                    (Equal | NotEqual, Bool, Bool) | (And | Or, Bool, Bool) => Bool,
                    (
                        Equal | NotEqual | Less | LessEqual | Greater | GreaterEqual,
                        Number,
                        Number,
                    ) => Bool,
                    _ => return None,
                }
            }
            _ => return None,
        })
    }

    /// Verify action operands and block shapes before runtime dispatch.
    fn statements(&self, statements: &[Statement], stochastic: bool, depth: usize) -> bool {
        use Kind::*;
        if statements.is_empty() || depth >= 128 {
            return false;
        }
        let is = |expr, kind| self.expression(expr, 0) == Some(kind);
        let target = |slot: usize| self.locals.get(slot) == Some(&Handle);
        statements.iter().all(|statement| match statement {
            Statement::When(predicate, statements) => {
                is(predicate, Bool) && self.statements(statements, stochastic, depth + 1)
            }
            Statement::Chance(probability, statements)
            | Statement::Rate(probability, statements) => {
                !stochastic
                    && is(probability, Number)
                    && self.statements(statements, true, depth + 1)
            }
            Statement::Action(action) => match action {
                Action::Set { slot, value } => self
                    .actor
                    .state
                    .get(*slot)
                    .is_some_and(|slot| is(value, slot.value_type.into())),
                Action::Move {
                    distance,
                    direction,
                } => is(distance, Number) && is(direction, Vector),
                Action::Take {
                    amount,
                    field,
                    store,
                } => {
                    is(amount, Number)
                        && *field < self.fields
                        && store.is_none_or(|slot| {
                            self.actor.state.get(slot).is_some_and(|store| {
                                store.value_type == ValueType::Scalar(Dimension::AMOUNT)
                            })
                        })
                }
                Action::ReleaseField { amount, field } => {
                    is(amount, Number) && *field < self.fields
                }
                Action::Capture(slot) | Action::Release(slot) => target(*slot),
                Action::Remove(slot) => slot.is_none_or(target),
                Action::Create(slot) => self.types.get(*slot).is_some_and(|ty| !ty.is_abstract),
                Action::Rupture => true,
            },
        })
    }
}

/// Validate the runtime slots needed by every named rule before construction.
fn rules(ty: &AgentType, program: &RuleProgram, fields: usize, path: &str) -> Result<()> {
    let mut names = HashSet::new();
    for rule in &ty.rules {
        let path = format!("{path}.rules[{}]", rule.name);
        super::unique(&mut names, &rule.name, &path)?;
        // Binding order determines which previously observed slots are in scope.
        let mut layout = Layout {
            types: &program.types,
            controls: &program.controls,
            actor: ty,
            fields,
            locals: Vec::new(),
        };
        for (slot, observation) in rule.observations.iter().enumerate() {
            let kind = layout.expression(observation, 0).ok_or_else(|| {
                DiagnosticCode::InvalidRuleValue.error(format_args!(
                    "{path}.observations[{slot}]: invalid expression operand or slot"
                ))
            })?;
            layout.locals.push(kind);
        }
        ensure!(
            layout.statements(&rule.statements, false, 0),
            DiagnosticCode::InvalidRuleValue.error(format_args!(
                "{path}: invalid action, guard, or nested stochastic instructions"
            ))
        );
    }
    Ok(())
}

/// Check saved selectors before the sampler indexes their resolved model slots.
///
/// # Parameters
/// - `model`: Shared model with validated native and authored type tables.
/// - `fields`: Number of resolved field slots.
///
/// # Returns
/// Success when every measurement can be prepared against a completed world.
///
/// # Errors
/// An invalid selector target, scope, or predicate slot is rejected.
pub(super) fn measurements(model: &Model, fields: usize) -> Result<()> {
    let regions = model.environment.regions.len();
    let types = model.cells.types.len();
    for measurement in &model.measurements {
        let valid = match &measurement.kind {
            MeasurementKind::Mean { field, region } => *field < fields && *region < regions,
            MeasurementKind::Count {
                target,
                scope,
                predicates,
            } => {
                let valid_target = match target {
                    CountTarget::Type(slot) => *slot < types,
                    CountTarget::Population(slot) => *slot < model.cells.populations.len(),
                };
                let valid_scope = match scope {
                    CountScope::Environment => true,
                    CountScope::Region(slot) => *slot < regions,
                    CountScope::Contents(slot) => *slot < types,
                };
                let mut seen = HashSet::new();
                valid_target
                    && valid_scope
                    && predicates.iter().all(|(slot, expr)| {
                        seen.insert(*slot)
                            && model.rules.types.get(*slot).is_some_and(|actor| {
                                let layout = Layout {
                                    types: &model.rules.types,
                                    controls: &model.rules.controls,
                                    actor,
                                    fields,
                                    locals: Vec::new(),
                                };
                                layout.expression(expr, 0) == Some(Kind::Bool)
                            })
                    })
            }
        };
        ensure!(
            valid,
            DiagnosticCode::InvalidRuleValue.error(format_args!(
                "measurements[{}]: invalid selector or predicate slot",
                measurement.label
            ))
        );
    }
    Ok(())
}
