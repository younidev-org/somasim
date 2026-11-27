//! Resolve rule guards and operands against immutable starting observations.
//!
//! Keep source ordering and stochastic group formation here so the transaction only
//! sees typed actions. Target handles retain their starting identity until application
//! rechecks eligibility against earlier accepted changes.

// Resolve expressions and typed handles through the same step snapshot.
use super::observe::{Observed, Snapshot};
// Propagate observation diagnostics before any proposal is applied.
use anyhow::Result;
// Keep stochastic groups on the tentative step stream.
use rand::{RngExt, rngs::SmallRng};
// Interpret lowered statements without depending on parsing or source spelling.
use somasim_model::rules::{Action, Statement, Value};

/// An atomic proposal. Stochastic draws choose groups before the mutable overlay is consulted.
pub(super) struct Group(
    /// Concrete effects in the order the transaction must apply them.
    pub(super) Vec<Effect>,
);

/// Concrete action operands read at the observation boundary.
pub(super) enum Effect {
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
