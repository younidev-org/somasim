//! Evaluate compiled expressions against a shared immutable agent and field snapshot.
//! Runtime handles are optional and transient. Group evaluation reads this
//! snapshot before any effects can change an agent, grid, or containment edge.
//! Local neighbor queries share a broad-phase index for the lifetime of one
//! starting generation. The exact radius and stable-ID tie break remain here.

// Use the compiled type and state layouts to interpret slot operands.
use super::Program;
// Report unavailable grids and nonfinite observations with engine diagnostics.
use crate::{Cell, ScalarField, diagnostic::DiagnosticCode};
// Use the same deterministic bucket implementation as native interactions.
use crate::environment::spatial::SpatialGrid;
use crate::limits::{MAX_DOMAIN_COORDINATE_UM, MIN_INTERACTION_RADIUS_UM};
use anyhow::{Result, ensure};
// Observe compiled operations without depending on the source parser.
use somasim_model::rules::{BinaryOp, Expr, UnaryOp, Value};
// Steps with no neighbor observations should allocate no index.
use std::cell::OnceCell;

/// Below this count, an inline scan avoids rebuilding even a small grid.
const MIN_INDEXED_CELLS: usize = 64;

/// A step's cached local-query width and index, aligned with the original cells.
pub(super) struct NearestIndex {
    /// Largest radius in µm for which the cached broad phase is used.
    radius: f64,
    /// Spatial buckets of all starting slots. Exact queries still filter compartments.
    grid: SpatialGrid,
}

/// Observed state or an optional stable agent handle.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Observed {
    /// Persistent value type, expressed in canonical model units.
    Value(Value),
    /// Optional stable agent ID from an environmental or containment query.
    Handle(Option<u64>),
}

impl Observed {
    /// Extract a scalar after type checking established the expression type. The numeric value is
    /// already in canonical units.
    ///
    /// # Parameters
    /// - `self`: Observation produced by a compiled scalar expression.
    ///
    /// # Returns
    /// The scalar value.
    ///
    /// # Panics
    /// A caller passes a non-scalar compiled value.
    pub(super) fn number(self) -> f64 {
        if let Self::Value(Value::Scalar(value)) = self {
            value
        } else {
            unreachable!("typed scalar")
        }
    }

    /// Extract a condition from a compiled Boolean expression. Use this to gate a branch without
    /// coercing numeric values.
    ///
    /// # Parameters
    /// - `self`: Observation produced by a compiled Boolean expression.
    ///
    /// # Returns
    /// The Boolean result.
    ///
    /// # Panics
    /// A caller passes a non-Boolean compiled value.
    pub(super) fn boolean(self) -> bool {
        if let Self::Value(Value::Bool(value)) = self {
            value
        } else {
            unreachable!("typed Boolean")
        }
    }

    /// Extract a direction or gradient after lowering supplied a vector type. Components retain their
    /// original scale.
    ///
    /// # Parameters
    /// - `self`: Observation produced by a compiled vector expression.
    ///
    /// # Returns
    /// The Cartesian vector in x, y, z order.
    ///
    /// # Panics
    /// A caller passes a non-vector compiled value.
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
    /// Committed layout and per-agent state from the same boundary as the cells.
    pub program: &'a Program,
    /// Live agents in stable storage order, including contained agents.
    pub cells: &'a [Cell],
    /// Ordered starting grids, with unavailable field slots represented explicitly.
    pub fields: &'a [Option<ScalarField>],
    /// Completed step index used to compute the actor's age.
    pub step: u32,
    /// Acting cell in the starting generation.
    pub cell: &'a Cell,
    /// Actor slot and step-owned neighbor cache. Isolated measurements may omit them.
    pub nearest_index: Option<(usize, &'a OnceCell<NearestIndex>)>,
}

impl<'a> Snapshot<'a> {
    /// Evaluate one compiled expression against the starting observations. Locals must contain the
    /// results of earlier bindings in declaration order.
    ///
    /// # Parameters
    /// - `self`: Immutable world observations for this actor.
    /// - `expr`: Checked expression with state and field indices.
    /// - `locals`: Previously resolved bindings for the same invocation.
    ///
    /// # Returns
    /// The typed value or transient handle without advancing the random stream.
    ///
    /// # Errors
    /// Returns an unavailable field or nonfinite expression value.
    ///
    /// # Panics
    /// Panics if the actor has no committed state or a compiled operand has an invalid slot or type.
    pub(super) fn eval(&self, expr: &Expr, locals: &[Observed]) -> Result<Observed> {
        // Keep state reads tied to the committed owner of this identity.
        let state = &self.program.live[&self.cell.id];
        let value = match expr {
            // Lowering already converted literals to canonical units.
            Expr::Literal(value) => *value,
            // Resolve state indices against the actor's compiled layout.
            Expr::State(slot) => state.values[*slot],
            // Preserve the original observation type, including absent handles.
            Expr::Local(slot) => return Ok(locals[*slot]),
            // Elapsed completed transitions convert to physical minutes once.
            Expr::Age => Value::Scalar(f64::from(self.step - state.born) * self.program.dt),
            // A rate expression uses the same interval as the scheduler.
            Expr::TimeStep => Value::Scalar(self.program.dt),
            Expr::Control(name) => {
                Value::Scalar(*self.program.definitions.controls.get(name).ok_or_else(|| {
                    DiagnosticCode::InvalidRuleValue.error(format_args!("unknown control {name}"))
                })?)
            }
            // Sample the field at the original actor center.
            Expr::Field(slot) => Value::Scalar(self.grid(*slot)?.sample(self.cell.position_um)),
            // A gradient becomes a direction candidate without normalizing away its magnitude.
            Expr::Gradient(slot) => {
                Value::Vector(self.grid(*slot)?.gradient(self.cell.position_um))
            }
            // Resolve a distance in µm against free agents at the starting boundary.
            Expr::Nearest(types, radius) => {
                return Ok(Observed::Handle(
                    self.nearest(types, self.eval(radius, locals)?.number()),
                ));
            }
            // Use traversal order to select the first matching direct child.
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
            // Test the immediate owner and optionally match its type ancestry.
            Expr::Inside(ty) => Value::Bool(state.parent.is_some_and(|parent| {
                ty.is_none_or(|ty| {
                    self.cells
                        .iter()
                        .find(|cell| cell.id == parent)
                        .is_some_and(|cell| self.program.matches(self.program.ty(cell), ty))
                })
            })),
            // An absent observation handle remains distinct from a live identity.
            Expr::Exists(inner) => Value::Bool(matches!(
                self.eval(inner, locals)?,
                Observed::Handle(Some(_))
            )),
            // Preserve the checked operand kind when applying unary operators.
            Expr::Unary(op, inner) => {
                let value = self.eval(inner, locals)?;
                match op {
                    UnaryOp::Negate => Value::Scalar(-value.number()),
                    UnaryOp::Not => Value::Bool(!value.boolean()),
                }
            }
            // Leave short-circuit behavior in the binary evaluator.
            Expr::Binary(op, left, right) => self.binary(*op, left, right, locals)?,
            // Evaluate components in world-axis order before checking finiteness.
            Expr::Vector([x, y, z]) => Value::Vector([
                self.eval(x, locals)?.number(),
                self.eval(y, locals)?.number(),
                self.eval(z, locals)?.number(),
            ]),
        };
        // Fail planning before a nonfinite value can reach a state write or field exchange.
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
        // The check applies uniformly to all numeric operations.
        Ok(Observed::Value(value))
    }

    /// Resolve a checked field reference before sampling. The field may be unavailable when callers
    /// provide an incomplete field set.
    ///
    /// # Parameters
    /// - `self`: Snapshot holding the starting lattice slots.
    /// - `slot`: Field index from the compiled expression.
    ///
    /// # Returns
    /// Borrow of the scalar lattice at the original observation boundary.
    ///
    /// # Errors
    /// Returns a field diagnostic if the slot is absent or unavailable.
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

    /// Select a matching free agent by center distance, with stable IDs breaking exact ties. A
    /// contained actor cannot observe environmental neighbors.
    ///
    /// # Parameters
    /// - `self`: Starting snapshot containing the actor and ordered cells.
    /// - `types`: Requested compiled types, including their descendants.
    /// - `radius`: Inclusive sensing radius in µm.
    ///
    /// # Returns
    /// The nearest matching stable ID, if any.
    fn nearest(&self, types: &[usize], radius: f64) -> Option<u64> {
        // Negative distances and contained actors have no environmental targets.
        if radius < 0.0 || self.program.live[&self.cell.id].parent.is_some() {
            return None;
        }
        // Preserve the exact squared-radius comparison, including zero-radius queries.
        let limit = radius.powi(2);
        // Wide queries are unlikely to exclude much of the supported domain.
        if radius < f64::from(MAX_DOMAIN_COORDINATE_UM)
            && self.cells.len() >= MIN_INDEXED_CELLS
            && let Some((slot, cache)) = self.nearest_index
        {
            let index = cache.get_or_init(|| {
                // Avoid ill-scaled bucket coordinates for zero or tiny query radii.
                let radius = radius.max(MIN_INTERACTION_RADIUS_UM);
                // Leave room for rounding at bucket faces. Exact filtering still uses the query radius.
                let grid =
                    SpatialGrid::new(self.cells.iter().map(|cell| cell.position_um), 2.0 * radius);
                NearestIndex { radius, grid }
            });
            // A later query may reach past the cached neighborhood. Scan it exactly in that case.
            if radius <= index.radius {
                // Both actor and cell slice refer to the same storage generation.
                return self.nearest_in(
                    index.grid.candidates(slot).map(|index| &self.cells[index]),
                    types,
                    limit,
                );
            }
        }
        // Isolated observations, small colonies and larger radii keep the scan.
        self.nearest_in(self.cells.iter(), types, limit)
    }

    /// Rank candidates with the same exact rules for indexed and unindexed queries.
    ///
    /// # Parameters
    /// - `self`: Snapshot with the source actor and compiled type definitions.
    /// - `candidates`: Live cells from a conservative broad phase or the entire starting colony.
    /// - `types`: Requested concrete and ancestor type slots.
    /// - `limit`: Inclusive squared sensing distance in µm².
    ///
    /// # Returns
    /// Nearest eligible stable ID, with the smaller ID winning exact distance ties.
    fn nearest_in(
        &self,
        candidates: impl Iterator<Item = &'a Cell>,
        types: &[usize],
        limit: f64,
    ) -> Option<u64> {
        // Filter inexpensive geometric misses before looking up containment or inheritance.
        candidates
            .filter_map(|cell| {
                // The actor cannot target its own identity.
                if cell.id == self.cell.id {
                    return None;
                }
                // Use the same metric whether or not the broad phase was indexed.
                let distance = distance_squared(cell.position_um, self.cell.position_um);
                if distance <= limit
                    && self.program.live[&cell.id].parent.is_none()
                    && types
                        .iter()
                        .any(|&ty| self.program.matches(self.program.ty(cell), ty))
                {
                    Some((distance, cell.id))
                } else {
                    None
                }
            })
            // Candidate iteration order differs across paths, so compare the full key.
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
            .map(|(_, id)| id)
    }

    /// Evaluate a compiled binary expression. Boolean short-circuiting avoids evaluating the unused
    /// branch and its possible diagnostics.
    ///
    /// # Parameters
    /// - `self`: Read-only snapshot supplying both operands.
    /// - `op`: Checked arithmetic, comparison, or logical operator.
    /// - `left`: Compiled left operand.
    /// - `right`: Compiled right operand.
    /// - `locals`: Earlier bindings visible to both operands.
    ///
    /// # Returns
    /// The canonical result, subject to the enclosing evaluation's finite check.
    ///
    /// # Errors
    /// Propagates failures of evaluated operands.
    fn binary(
        &self,
        op: BinaryOp,
        left: &Expr,
        right: &Expr,
        locals: &[Observed],
    ) -> Result<Value> {
        use BinaryOp::*;
        // Evaluate the left operand first for source-ordered diagnostics.
        let lhs = self.eval(left, locals)?;
        // Skip the right operand when the left Boolean already determines the result.
        if (op == And && !lhs.boolean()) || (op == Or && lhs.boolean()) {
            return Ok(Value::Bool(lhs.boolean()));
        }
        // Only evaluate the right operand when it can affect the result.
        let rhs = self.eval(right, locals)?;
        // Comparisons involving a missing target cannot produce a match.
        if matches!(lhs, Observed::Handle(None)) || matches!(rhs, Observed::Handle(None)) {
            return Ok(Value::Bool(false));
        }
        // Use the lowered operator and leave numeric range checking to the enclosing expression.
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

/// Compare center separations without taking square roots. Use this consistently for range and
/// overlap tests.
///
/// # Parameters
/// - `a`: First center in µm in x, y, z order.
/// - `b`: Second center in the same frame and units.
///
/// # Returns
/// Squared Euclidean distance in µm².
pub(super) fn distance_squared(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| (a - b).powi(2)).sum()
}

// Keep the exact query and its compiled type fixtures local to the observer.
#[cfg(test)]
#[path = "../../../tests/unit/observations.rs"]
mod tests;
