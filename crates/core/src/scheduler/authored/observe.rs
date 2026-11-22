//! Evaluate compiled expressions against a shared immutable agent and field snapshot.
//! Runtime handles are optional and transient. They never become persistent state.

use super::Program;
use crate::{Cell, ScalarField, diagnostic::DiagnosticCode};
use anyhow::{Result, ensure};
use somasim_model::rules::{BinaryOp, Expr, UnaryOp, Value};

/// Observed state or an optional stable agent handle.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Observed {
    Value(Value),
    Handle(Option<u64>),
}

impl Observed {
    pub(super) fn number(self) -> f64 {
        if let Self::Value(Value::Scalar(value)) = self {
            value
        } else {
            unreachable!("typed scalar")
        }
    }

    pub(super) fn boolean(self) -> bool {
        if let Self::Value(Value::Bool(value)) = self {
            value
        } else {
            unreachable!("typed Boolean")
        }
    }

    pub(super) fn vector(self) -> [f64; 3] {
        if let Self::Value(Value::Vector(value)) = self {
            value
        } else {
            unreachable!("typed vector")
        }
    }
}

/// Data available to one actor at the observation boundary.
pub(super) struct Snapshot<'a> {
    pub program: &'a Program,
    pub cells: &'a [Cell],
    pub fields: &'a [Option<ScalarField>],
    pub step: u32,
    pub cell: &'a Cell,
}

impl Snapshot<'_> {
    /// Evaluate an expression using the actor and any previously bound local observations.
    ///
    /// # Parameters
    /// - `expr`: A checked expression that addresses the actor's compiled state layout.
    /// - `locals`: Earlier bindings in the current rule's observation block.
    ///
    /// # Returns
    /// The expression value without changing the world or random stream.
    ///
    /// # Errors
    /// A dynamic numeric operation yielded a nonfinite value.
    pub(super) fn eval(&self, expr: &Expr, locals: &[Observed]) -> Result<Observed> {
        let state = &self.program.live[&self.cell.id];
        let value = match expr {
            Expr::Literal(value) => *value,
            Expr::State(slot) => state.values[*slot],
            Expr::Local(slot) => return Ok(locals[*slot]),
            Expr::Age => Value::Scalar(f64::from(self.step - state.born) * self.program.dt),
            Expr::TimeStep => Value::Scalar(self.program.dt),
            Expr::Field(slot) => Value::Scalar(self.grid(*slot)?.sample(self.cell.position_um)),
            Expr::Gradient(slot) => {
                Value::Vector(self.grid(*slot)?.gradient(self.cell.position_um))
            }
            Expr::Nearest(types, radius) => {
                return Ok(Observed::Handle(
                    self.nearest(types, self.eval(radius, locals)?.number()),
                ));
            }
            Expr::Contained(ty) => {
                return Ok(Observed::Handle(
                    self.cells
                        .iter()
                        .find(|cell| {
                            self.program.live[&cell.id].parent == Some(self.cell.id)
                                && self.program.matches(self.program.ty(cell), *ty)
                        })
                        .map(|cell| cell.id),
                ));
            }
            Expr::Inside(ty) => Value::Bool(state.parent.is_some_and(|parent| {
                ty.is_none_or(|ty| {
                    self.cells
                        .iter()
                        .find(|cell| cell.id == parent)
                        .is_some_and(|cell| self.program.matches(self.program.ty(cell), ty))
                })
            })),
            Expr::Exists(inner) => Value::Bool(matches!(
                self.eval(inner, locals)?,
                Observed::Handle(Some(_))
            )),
            Expr::Unary(op, inner) => {
                let value = self.eval(inner, locals)?;
                match op {
                    UnaryOp::Negate => Value::Scalar(-value.number()),
                    UnaryOp::Not => Value::Bool(!value.boolean()),
                }
            }
            Expr::Binary(op, left, right) => self.binary(*op, left, right, locals)?,
            Expr::Vector([x, y, z]) => Value::Vector([
                self.eval(x, locals)?.number(),
                self.eval(y, locals)?.number(),
                self.eval(z, locals)?.number(),
            ]),
        };
        ensure!(
            match value {
                Value::Scalar(value) => value.is_finite(),
                Value::Vector(vector) => vector.iter().all(|value| value.is_finite()),
                Value::Bool(_) => true,
            },
            DiagnosticCode::InvalidRuleValue.error(format_args!(
                "agent {} produced a nonfinite expression value",
                self.cell.id
            ))
        );
        Ok(Observed::Value(value))
    }

    fn grid(&self, slot: usize) -> Result<&ScalarField> {
        self.fields
            .get(slot)
            .and_then(Option::as_ref)
            .ok_or_else(|| {
                DiagnosticCode::UnavailableField
                    .error(format_args!("authored field slot {slot}"))
                    .into()
            })
    }

    /// Keep spatial queries in the current world compartment, with stable ties.
    fn nearest(&self, types: &[usize], radius: f64) -> Option<u64> {
        if radius < 0.0 || self.program.live[&self.cell.id].parent.is_some() {
            return None;
        }
        // shortcut: scan ordered cells until variable-radius observation profiles justify a shared index.
        self.cells
            .iter()
            .filter(|cell| {
                cell.id != self.cell.id
                    && self.program.live[&cell.id].parent.is_none()
                    && types
                        .iter()
                        .any(|&ty| self.program.matches(self.program.ty(cell), ty))
            })
            .map(|cell| {
                (
                    distance_squared(cell.position_um, self.cell.position_um),
                    cell.id,
                )
            })
            .filter(|(distance, _)| *distance <= radius.powi(2))
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
            .map(|(_, id)| id)
    }

    fn binary(
        &self,
        op: BinaryOp,
        left: &Expr,
        right: &Expr,
        locals: &[Observed],
    ) -> Result<Value> {
        use BinaryOp::*;
        let lhs = self.eval(left, locals)?;
        if (op == And && !lhs.boolean()) || (op == Or && lhs.boolean()) {
            return Ok(Value::Bool(lhs.boolean()));
        }
        let rhs = self.eval(right, locals)?;
        if matches!(lhs, Observed::Handle(None)) || matches!(rhs, Observed::Handle(None)) {
            return Ok(Value::Bool(false));
        }
        Ok(match op {
            Add => Value::Scalar(lhs.number() + rhs.number()),
            Subtract => Value::Scalar(lhs.number() - rhs.number()),
            Multiply => Value::Scalar(lhs.number() * rhs.number()),
            Divide => Value::Scalar(lhs.number() / rhs.number()),
            Min => Value::Scalar(lhs.number().min(rhs.number())),
            Equal => Value::Bool(lhs == rhs),
            NotEqual => Value::Bool(lhs != rhs),
            Less => Value::Bool(lhs.number() < rhs.number()),
            LessEqual => Value::Bool(lhs.number() <= rhs.number()),
            Greater => Value::Bool(lhs.number() > rhs.number()),
            GreaterEqual => Value::Bool(lhs.number() >= rhs.number()),
            And | Or => Value::Bool(rhs.boolean()),
        })
    }
}

pub(super) fn distance_squared(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| (a - b).powi(2)).sum()
}
