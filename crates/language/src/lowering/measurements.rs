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
    Section::body(node)?
        .iter()
        .map(|item| {
            if !matches!(item.body, Body::Statement) {
                return Err(unsupported(item));
            }
            let mut words = item.head.split_whitespace();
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
                        if predicates.is_empty() {
                            if let CountTarget::Type(base) = target {
                                predicate(&expression, span, base)?;
                            }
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
            Ok(Measurement {
                label: item.head.split_whitespace().collect::<Vec<_>>().join(" "),
                kind,
            })
        })
        .collect()
}

/// Walk inheritance after the compiler checks that it is acyclic.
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

/// Resolve spatial and containment scopes in their own namespaces.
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

/// Resolve one source reference to its declaration slot.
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
