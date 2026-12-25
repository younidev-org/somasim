//! Flatten experimental conditions into the model's existing supply and seed settings.
//!
//! Only the source retains inheritance. Runtime receives a complete condition in
//! authored order, with region lists expanded to preserve setup and overlap semantics.

// Share source spans, scope checks, and the forward-resolution stack limit.
use super::{
    DeclarationSpans, MAX_PENDING_DECLARATIONS, at, expression::Parameters, keyword, name, named,
    reference, section::Section, unique,
};
// Use the same keyword, punctuation, and unit definitions as other declarations.
use crate::{
    Diagnostic,
    ast::Node,
    quantity::Unit,
    syntax::{symbol, word},
};
// Emit the resolved model without introducing an engine dependency.
use somasim_model::{
    Condition, Environment, Field, FieldBoundaryPolicy, FieldSupply, Region, RegionalSupply,
    SeedOverride,
};
// Cache ancestors by name independently of authored order.
use std::collections::{BTreeMap, HashMap};

/// Read a condition name and optional single parent from its header.
///
/// # Parameters
/// - `node`: Condition declaration with its original source span.
///
/// # Returns
/// The validated declaration name and optional parent name.
///
/// # Errors
/// Reports invalid names or a malformed inheritance clause.
pub(super) fn header(node: &Node) -> Result<(&str, Option<&str>), Diagnostic> {
    // Match the same EXTENDS form used by agent declarations.
    match node.head.split_whitespace().collect::<Vec<_>>().as_slice() {
        [_, id] => Ok((name(node, id)?, None)),
        [_, id, word::EXTENDS, parent] => Ok((name(node, id)?, Some(name(node, parent)?))),
        _ => Err(at(
            node,
            "INVALID_CONDITION_HEADER",
            format!(
                "expected a condition name followed by optional {} parent",
                word::EXTENDS
            ),
        )),
    }
}

/// Resolve all declared conditions, allowing a parent to appear later in the file.
///
/// # Parameters
/// - `nodes`: Top-level declarations in authored order.
/// - `environment`: Shared field and region definitions.
/// - `params`: Resolved source parameters.
///
/// # Returns
/// Complete conditions in source order, including the authored default first.
///
/// # Errors
/// Reports bad declarations, unavailable parents, cycles, or excessive depth.
pub(super) fn lower(
    nodes: &[Node],
    environment: &Environment,
    params: &Parameters,
) -> Result<Vec<Condition>, Diagnostic> {
    // Index headers before resolving bodies to support references in both directions.
    let mut order = Vec::new();
    let mut declarations = HashMap::new();
    for node in nodes.iter().filter(|node| keyword(node) == word::CONDITION) {
        let (id, parent) = header(node)?;
        order.push(id);
        declarations.insert(id, (node, parent));
    }
    let mut resolved = HashMap::new();
    // Resolve shared ancestors once while retaining the authored selection order.
    for &id in &order {
        resolve(id, &declarations, environment, params, &mut resolved)?;
    }
    Ok(order
        .into_iter()
        .map(|id| resolved.remove(id).expect("resolved condition"))
        .collect())
}

/// Resolve a condition on the current parent path and cache the complete result.
///
/// # Parameters
/// - `id`: Validated name present in the source declarations.
/// - `declarations`: Original nodes and parent references indexed by name.
/// - `environment`: Shared field and region definitions.
/// - `params`: Resolved source parameters.
/// - `resolved`: Completed conditions that can be reused by later children.
///
/// # Returns
/// Success after adding this condition to the cache.
///
/// # Errors
/// Reports invalid parent references, cycles, excessive depth, or invalid supplies.
fn resolve<'a>(
    id: &'a str,
    declarations: &HashMap<&'a str, (&Node, Option<&'a str>)>,
    environment: &Environment,
    params: &Parameters,
    resolved: &mut HashMap<&'a str, Condition>,
) -> Result<(), Diagnostic> {
    // Follow unresolved parents without adding Rust stack frames for long source chains.
    let mut pending = Vec::new();
    let mut next = Some(id);
    while let Some(id) = next.filter(|id| !resolved.contains_key(id)) {
        let (node, parent) = declarations[id];
        if pending.contains(&id) {
            return Err(at(
                node,
                "INHERITANCE_CYCLE",
                format!("condition inheritance cycle includes {id}"),
            ));
        }
        if pending.len() >= MAX_PENDING_DECLARATIONS {
            return Err(at(
                node,
                "INHERITANCE_DEPTH",
                format!("more than {MAX_PENDING_DECLARATIONS} conditions need resolution at once"),
            ));
        }
        // Validate the reference at the child header before following it.
        if let Some(parent) = parent {
            reference(node, parent, declarations.keys().copied(), "condition")?;
        }
        pending.push(id);
        next = parent;
    }
    // Unwind from the oldest unresolved ancestor so each child sees a complete parent.
    for id in pending.into_iter().rev() {
        let (node, parent) = declarations[id];
        let complete = condition(
            node,
            id,
            environment.fields.as_deref().unwrap_or_default(),
            &environment.regions,
            params,
            parent.map(|parent| &resolved[parent]),
        )?;
        resolved.insert(id, complete);
    }
    Ok(())
}

/// Read one region name or a bracketed list from a supply heading.
///
/// # Parameters
/// - `node`: Regional supply block with a name or list after its keyword.
///
/// # Returns
/// Valid identifiers in source order.
///
/// # Errors
/// Reports an empty list, invalid names, or malformed list punctuation.
fn targets(node: &Node) -> Result<Vec<&str>, Diagnostic> {
    // Retain the existing single-identifier path for non-list headings.
    let tail = node
        .head
        .split_once(char::is_whitespace)
        .map_or("", |(_, tail)| tail.trim());
    if let Some(inner) = tail
        .strip_prefix(symbol::OPEN_BRACKET)
        .and_then(|list| list.strip_suffix(symbol::CLOSE_BRACKET))
    {
        return inner
            .split(symbol::COMMA)
            .map(|entry| name(node, entry.trim()))
            .collect();
    }
    Ok(vec![named(node)?])
}

/// Apply the child block to its inherited settings. Root conditions supply every field.
/// Check duplicates within one block while allowing explicit overrides of inherited values.
///
/// # Parameters
/// - `node`: Condition block containing field-qualified supply blocks.
/// - `id`: Condition identifier already checked and reserved by the caller.
/// - `fields`: Fields in declaration order, with their shared face policies.
/// - `regions`: Declared regions available to localized supplies.
/// - `params`: Compile-time parameters in canonical model units.
/// - `parent`: Flattened parent. Omitted child settings retain its values.
///
/// # Returns
/// A condition with supplies and seed overrides keyed by declaration name.
/// Shared validation resolves both against their own ordered namespaces.
///
/// # Errors
/// Reports unsupported block forms, unknown fields, duplicate or missing supplies,
/// invalid supply settings or region references, and malformed or duplicate seed overrides.
fn condition(
    node: &Node,
    id: &str,
    fields: &[Field],
    regions: &[Region],
    params: &Parameters,
    parent: Option<&Condition>,
) -> Result<Condition, Diagnostic> {
    // Supplies and seed overrides bind different namespaces within the same condition.
    let mut control_overrides = parent
        .map(|base| base.control_overrides.clone())
        .unwrap_or_default();
    let mut seen_controls = DeclarationSpans::new();
    // Copy the flattened parent so updating a child never changes its siblings.
    let mut seed_overrides = parent
        .map(|base| base.seed_overrides.clone())
        .unwrap_or_default();
    let mut supplies = parent
        .and_then(|base| base.fields.clone())
        .unwrap_or_default();
    // Inherited entries do not count toward duplicate declarations in the child.
    let mut seen_seeds = DeclarationSpans::new();
    let mut seen_fields = DeclarationSpans::new();
    // Keep the original order for source checks and duplicate diagnostics.
    for item in Section::body(node)? {
        let kind = keyword(item);
        if kind == word::CONTROL {
            let id = named(item)?;
            if !params.controls.contains_key(id) {
                return Err(at(
                    item,
                    "UNKNOWN_REFERENCE",
                    format!("unknown control {id}"),
                ));
            }
            unique(item, &mut seen_controls, id)?;
            let (text, span) = super::value(item)?;
            let value = super::expression::scalar(
                text,
                span,
                somasim_model::rules::Dimension::SCALAR,
                params,
            )?;
            control_overrides.insert(id.into(), value);
            continue;
        }
        if !matches!(kind, word::FOR | word::SEED_POPULATION)
            || !matches!(item.body, crate::ast::Body::Block(_))
        {
            return Err(super::unsupported(item));
        }
        if kind == word::SEED_POPULATION {
            // The shared validator binds this name after founder declarations are known.
            let name = named(item)?;
            // Override shape only. Counts and population order must stay matched.
            let scope = Section::checked(params, item, &[word::CENTER, word::RADIUS], &[])?;
            let center_um = scope
                // Read optional centers through the same canonical unit conversion as founders.
                .find(word::CENTER)
                .map(|_| scope.vector(word::CENTER, Unit::Length))
                .transpose()?;
            // A radius override can be declared independently of its center.
            let radius_um = scope.optional(word::RADIUS, Unit::Length)?;
            // Reject declarations that make no change and are likely incomplete drafts.
            if center_um.is_none() && radius_um.is_none() {
                return Err(at(
                    item,
                    "MISSING_PROPERTY",
                    "expected Center or Radius in a seed override",
                ));
            }
            // Merge geometry properties separately so a child can change only its radius.
            unique(item, &mut seen_seeds, name)?;
            let prior = seed_overrides.get(name);
            seed_overrides.insert(
                name.to_owned(),
                SeedOverride {
                    center_um: center_um.or_else(|| prior.and_then(|seed| seed.center_um)),
                    radius_um: radius_um.or_else(|| prior.and_then(|seed| seed.radius_um)),
                },
            );
            continue;
        }
        // The supply head names exactly one grid.
        let field_name = named(item)?;
        // Read the target grid definition to determine the supply's requirements.
        let field = fields
            // Search the same environment fields that will receive these supplies.
            .iter()
            // Match the full field name to select its policy.
            .find(|field| field.name == field_name)
            // Report unresolved names at the supply block before interpreting its contents.
            .ok_or_else(|| {
                // Reuse the language diagnostic used for unknown references.
                at(
                    // The supply header contains the reference that failed.
                    item,
                    // An unknown field is distinct from a missing required supply.
                    "UNKNOWN_REFERENCE",
                    // Include the name that could not be matched.
                    format!("unknown field {field_name}"),
                )
            })?;
        // Reject a repeated block in this condition, then apply the local patch.
        unique(item, &mut seen_fields, field_name)?;
        let supply = supply(item, field, regions, params, supplies.remove(field_name))?;
        supplies.insert(field_name.into(), supply);
    }
    // Report the first unsupplied field in declaration order for a deterministic error.
    if let Some(field) = fields
        // The environment list is the authoritative set of required supplies.
        .iter()
        // Each grid must receive an initial concentration from the condition.
        .find(|field| !supplies.contains_key(&field.name))
    {
        // Reject an incomplete condition before it can initialize grids.
        return Err(at(
            // There is no missing child span, so label its containing condition.
            node,
            // Use the missing-property code for the required block.
            "MISSING_PROPERTY",
            // Name the field and show which block heading to add.
            format!("expected a {} {} block", word::FOR, field.name),
        ));
    }
    // Publish one complete set of named field settings for this run condition.
    Ok(Condition {
        // Own the reserved identifier used to select the condition for a run.
        id: id.into(),
        // Supply initial concentrations through the named entries for every field.
        initial_oxygen_um: None,
        // Carry each fixed-face concentration on its named field supply.
        boundary_oxygen_um: None,
        // Publish the flattened field settings using the existing model contract.
        fields: Some(supplies),
        // Soma conditions leave contact probabilities as configured on each cell type.
        kill_probability_overrides: BTreeMap::new(),
        seed_overrides,
        control_overrides,
    })
}

/// Lower one field's base concentration and optional regional supplies after
/// resolving the field name. Match the fixed face or zero-flux policy here so
/// the diagnostic can point at the relevant supply property or block.
///
/// # Parameters
/// - `node`: A field-qualified supply block inside a condition.
/// - `field`: Shared grid definition whose face policy governs this supply.
/// - `regions`: Declared regions available as targets for the local supplies.
/// - `params`: Compile-time parameters in canonical model units.
/// - `inherited`: Prior field settings, when this condition extends another.
///
/// # Returns
/// Concentrations in µM and source rates in µM/min. Regional entries retain
/// authored order so runtime overlap precedence and addition order are stable.
///
/// # Errors
/// Reports a boundary mismatch, missing or invalid properties, and unknown or
/// repeated region references.
fn supply(
    node: &Node,
    field: &Field,
    regions: &[Region],
    params: &Parameters,
    inherited: Option<FieldSupply>,
) -> Result<FieldSupply, Diagnostic> {
    // Accept base concentrations and region-qualified overrides for this grid.
    let scope = Section::checked(params, node, &[word::INITIAL, word::BOUNDARY], &[word::IN])?;
    // Match construction-time concentrations to the field's declared face behavior.
    let boundary_um = match field.boundary_policy {
        // Reservoir faces require a separate, explicit concentration.
        FieldBoundaryPolicy::FixedConcentration => {
            // Use the explicit µM value or retain the inherited fixed-face concentration.
            Some(
                match inherited.as_ref().and_then(|supply| supply.boundary_um) {
                    Some(value) => scope
                        .optional(word::BOUNDARY, Unit::Concentration)?
                        .unwrap_or(value),
                    None => scope.number(word::BOUNDARY, Unit::Concentration)?,
                },
            )
        }
        // Sealed faces evolve from the same base concentration as other nodes.
        FieldBoundaryPolicy::ZeroFlux => {
            // Reject a supplied reservoir value since this face policy cannot use it.
            if let Some(key) = scope.find(word::BOUNDARY) {
                // Explain the policy mismatch on the unexpected setting.
                return Err(at(
                    // Label the supplied boundary property.
                    key,
                    // Use the face-policy diagnostic to indicate why it is invalid.
                    "INVALID_BOUNDARY_POLICY",
                    // Identify which property to remove for this exact policy.
                    format!("omit {} for {}", word::BOUNDARY, word::ZERO_FLUX),
                ));
            }
            // Leave the reservoir slot absent for the sealed-grid initialization path.
            None
        }
    };
    // Preserve parent application order so an edit keeps its overlap precedence.
    let initial_um = match &inherited {
        Some(base) => scope
            .optional(word::INITIAL, Unit::Concentration)?
            .unwrap_or(base.initial_um),
        None => scope.number(word::INITIAL, Unit::Concentration)?,
    };
    let mut localized = inherited.map(|base| base.regions).unwrap_or_default();
    let mut seen = DeclarationSpans::new();
    // Expand each ordered list into the same entries as distinct single-region blocks.
    for item in scope.items.iter().filter(|item| keyword(item) == word::IN) {
        let local = Section::checked(params, item, &[word::INITIAL, word::SOURCE], &[])?;
        let initial = local.optional(word::INITIAL, Unit::Concentration)?;
        let source = local.optional(word::SOURCE, Unit::ConcentrationRate)?;
        for region in targets(item)? {
            reference(item, region, regions.iter().map(Region::name), "region")?;
            unique(item, &mut seen, region)?;
            if let Some(prior) = localized.iter_mut().find(|entry| entry.region == region) {
                // Only explicitly supplied properties replace inherited values.
                prior.initial_um = initial.or(prior.initial_um);
                prior.source_um_per_min = source.unwrap_or(prior.source_um_per_min);
            } else {
                // New entries extend the parent order in their authored sequence.
                localized.push(RegionalSupply {
                    region: region.into(),
                    initial_um: initial,
                    source_um_per_min: source.unwrap_or_default(),
                });
            }
        }
    }
    Ok(FieldSupply {
        initial_um,
        boundary_um,
        regions: localized,
    })
}
