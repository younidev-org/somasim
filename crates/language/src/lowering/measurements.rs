//! Resolve selectors where source spans and declaration order are still available.
//! Compile predicates per candidate type to retain the correct inherited state slots.

use super::{Section, at, unsupported};
use crate::{
    Diagnostic,
    ast::{Body, Node},
    syntax::{symbol, word},
};
use somasim_model::{
    CellType, CountScope, CountTarget, Field, Measurement, MeasurementKind, Population, Region,
    rules::{Expr, RuleProgram},
};
use std::ops::Range;

/// Detect predicates in both bare and explicitly named measurements.
pub(super) fn has_predicate(item: &Node) -> bool {
    let selector = match &item.body {
        Body::Value(text, _) => text,
        _ => &item.head,
    };
    selector.split_whitespace().any(|word| word == word::WHERE)
}

/// Resolve the authored measurement list without touching the numerical engine.
///
/// # Parameters
/// - `node`: The single measurements block.
/// - `populations`: Founder declarations in engine slot order.
/// - `types`: Definitions in compiler slot order.
/// - `regions`: Spatial scopes in declaration order.
/// - `fields`: Scalar lattices in declaration order.
/// - `program`: Resolved type inheritance.
/// - `predicate`: Boolean expression compiler scoped to one candidate type.
///
/// # Returns
/// Ordered observations ready for completed-state sampling.
///
/// # Errors
/// Reports malformed statements, unknown references, or ill-typed predicates.
pub(super) fn lower(
    node: &Node,
    populations: &[(&Node, Population)],
    types: &[CellType],
    regions: &[Region],
    fields: &[Field],
    program: &RuleProgram,
    predicate: impl Fn(&str, Range<usize>, usize) -> Result<Expr, Diagnostic>,
) -> Result<Vec<Measurement>, Diagnostic> {
    let mut seen = super::DeclarationSpans::new();
    Section::body(node)?
        .iter()
        .map(|item| {
            let (selector, label) = match &item.body {
                Body::Statement => (
                    item.head.as_str(),
                    item.head.split_whitespace().collect::<Vec<_>>().join(" "),
                ),
                Body::Value(text, _) => (text.as_str(), super::name(item, &item.head)?.to_owned()),
                _ => return Err(unsupported(item)),
            };
            super::unique(item, &mut seen, &label)?;
            let mut words = selector.split_whitespace();
            let (Some(operation), Some(name), Some(word::IN)) =
                (words.next(), words.next(), words.next())
            else {
                return Err(unsupported(item));
            };
            let tail: Vec<_> = words.collect();
            let kind = match operation {
                word::MEAN if tail.len() == 1 => MeasurementKind::Mean {
                    field: slot(
                        item,
                        name,
                        fields.iter().map(|field| field.name.as_str()),
                        "field",
                    )?,
                    region: slot(item, tail[0], regions.iter().map(Region::name), "region")?,
                },
                word::COUNT => {
                    let target = if let Some(slot) =
                        populations.iter().position(|(_, group)| group.id == name)
                    {
                        CountTarget::Population(slot)
                    } else {
                        CountTarget::Type(slot(
                            item,
                            name,
                            types.iter().map(|ty| ty.id.as_str()),
                            "population or agent type",
                        )?)
                    };
                    let where_at = tail.iter().position(|word| *word == word::WHERE);
                    let scope = count_scope(
                        item,
                        &tail[..where_at.unwrap_or(tail.len())],
                        regions,
                        types,
                    )?;
                    let mut predicates = Vec::new();
                    if let Some(where_at) = where_at {
                        let expression = tail[where_at + 1..].join(" ");
                        let span = item.span.end.saturating_sub(expression.len())..item.span.end;
                        for (index, ty) in types.iter().enumerate() {
                            let matches = match target {
                                CountTarget::Population(slot) => {
                                    populations[slot].1.cell_type == ty.id
                                }
                                CountTarget::Type(base) => matches_type(program, index, base),
                            };
                            if matches && !program.types.get(index).is_some_and(|ty| ty.is_abstract)
                            {
                                predicates
                                    .push((index, predicate(&expression, span.clone(), index)?));
                            }
                        }
                        // A selector with no possible live instances still needs a valid predicate.
                        if predicates.is_empty()
                            && let CountTarget::Type(base) = target
                        {
                            // The declaration itself supplies state names for an abstract base.
                            predicate(&expression, span, base)?;
                        }
                    }
                    MeasurementKind::Count {
                        target,
                        scope,
                        predicates,
                    }
                }
                _ => return Err(unsupported(item)),
            };
            Ok(Measurement { label, kind })
        })
        .collect()
}

/// Walk the validated inheritance chain to identify each layout needed by a measurement predicate.
/// The type itself satisfies its selector.
///
/// # Parameters
/// - `program`: Resolved type layouts and parent links.
/// - `candidate`: Concrete candidate index.
/// - `base`: Selected type index.
///
/// # Returns
/// Whether the candidate is the selected type or its descendant.
fn matches_type(program: &RuleProgram, mut candidate: usize, base: usize) -> bool {
    loop {
        if candidate == base {
            return true;
        }
        let Some(parent) = program.types.get(candidate).and_then(|ty| ty.parent) else {
            return false;
        };
        candidate = parent;
    }
}

/// Resolve the environment, geometric region, or containment scope in its own namespace. Keep the
/// result typed so runtime readers cannot confuse a region slot with a type slot.
///
/// # Parameters
/// - `item`: Authored Count statement used for diagnostics.
/// - `words`: Scope tokens before an optional predicate.
/// - `regions`: Named regions in declaration order.
/// - `types`: Agent type table in declaration order.
///
/// # Returns
/// The selected completed-state scope.
///
/// # Errors
/// Reports malformed scope syntax or an unknown region or type.
fn count_scope(
    item: &Node,
    words: &[&str],
    regions: &[Region],
    types: &[CellType],
) -> Result<CountScope, Diagnostic> {
    if words == [word::ENVIRONMENT_SCOPE] {
        return Ok(CountScope::Environment);
    }
    let scope = words.join(" ");
    if let Some(container) = scope
        .strip_prefix(word::CONTENTS)
        .map(str::trim_start)
        .and_then(|value| value.strip_prefix(symbol::OPEN_PAREN))
        .and_then(|value| value.strip_suffix(symbol::CLOSE_PAREN))
    {
        return slot(
            item,
            container.trim(),
            types.iter().map(|ty| ty.id.as_str()),
            "container type",
        )
        .map(CountScope::Contents);
    }
    if words.len() != 1 {
        return Err(unsupported(item));
    }
    slot(item, words[0], regions.iter().map(Region::name), "region").map(CountScope::Region)
}

/// Resolve a source name in an ordered measurement namespace. Keep the diagnostic tied to the
/// statement that needs the reference.
///
/// # Parameters
/// - `item`: Authored measurement location.
/// - `name`: Identifier to find.
/// - `names`: Candidate names in runtime slot order.
/// - `kind`: Namespace description for the diagnostic.
///
/// # Returns
/// Index in the supplied declaration table.
///
/// # Errors
/// Reports an unresolved name.
fn slot<'a>(
    item: &Node,
    name: &str,
    mut names: impl Iterator<Item = &'a str>,
    kind: &str,
) -> Result<usize, Diagnostic> {
    names
        .position(|candidate| candidate == name)
        .ok_or_else(|| at(item, "UNKNOWN_REFERENCE", format!("unknown {kind} {name}")))
}
