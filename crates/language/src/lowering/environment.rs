//! Lower the cubic domain, named fields, regions, and their condition supplies.
//!
//! Build the environment before reading conditions so their references can be
//! checked at the source line. The model keeps field declarations in slot order
//! and regional supplies in application order. Shared validation checks domain
//! geometry and time-step-dependent stability before the runtime builds grids.

// Share the model version, declaration grammar helpers, and diagnostic anchors.
use super::{
    DeclarationSpans, MODEL_SCHEMA_VERSION, at,
    expression::Parameters,
    keyword, name, named, reference,
    section::{Section, unsupported, value},
    unique,
};
// Read the parsed source and normalize quantities before model validation.
use crate::{
    Diagnostic,
    ast::Node,
    quantity::Unit,
    syntax::{symbol, word},
};
// Emit the same field and condition schema used by other model loaders.
use somasim_model::{
    Condition, Environment, Field, FieldBoundaryPolicy, FieldSupply, Region, RegionalSupply,
    SeedOverride,
};
// Use name-keyed supplies while keeping declaration order in the model vectors.
use std::collections::BTreeMap;

/// Lower the domain before processing cells or conditions. Preserve field and
/// region declaration order for the indices assigned by shared validation.
///
/// # Parameters
/// - `node`: Unique `ENVIRONMENT` block with bounds, fields, and optional regions.
/// - `params`: Compile-time parameters in canonical model units.
///
/// # Returns
/// A named-field environment with integral cubic wall coordinates in µm.
///
/// # Errors
/// Reports unsupported block forms, malformed or duplicate properties, invalid
/// names or wall coordinates, and duplicate fields or regions.
pub(super) fn environment(node: &Node, params: &Parameters) -> Result<Environment, Diagnostic> {
    // Permit only the domain bounds and the two named declaration families.
    let scope = Section::checked(params, node, &[word::BOUNDS], &[word::FIELD, word::REGION])?;
    // Both wall coordinates are shared by all three axes of the cube.
    let bounds = scope.vector::<2>(word::BOUNDS, Unit::Length)?;
    // Check the shared model's integer representation before casting the wall positions.
    if !bounds.iter().copied().all(|bound| {
        // Reject any value the cast would truncate or saturate after conversion to µm.
        (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&bound) && bound.fract() == 0.0
    }) {
        // Recover the bounds property so the user can find the invalid wall positions.
        let key = scope.required(word::BOUNDS, Ok)?;
        // Stop lowering before an unrepresentable wall can change the domain.
        return Err(at(
            // Label the property containing the pair.
            key,
            // Distinguish an unrepresentable wall from a malformed length literal.
            "INVALID_BOUNDS",
            // Give the storage constraint in the model's canonical unit.
            "shared bounds must be integer micrometers",
        ));
    }
    // Retain source order so each named grid receives its authored slot.
    let mut fields = Vec::new();
    // Retain the order used when validation resolves region indices.
    let mut regions = Vec::new();
    // Traverse the checked source slice directly to keep both declaration orders.
    for item in scope.items {
        // The first word dispatches declarations that also carry names.
        match keyword(item) {
            // Every field block supplies a named grid definition.
            word::FIELD => {
                // Require exactly one valid grid identifier in the head.
                let name = named(item)?;
                // Append only a complete field so indices follow the source.
                fields.push(field(item, name, params)?);
            }
            // Every region block supplies geometry for use by seeds and fields.
            word::REGION => {
                // Parse the constructor and its properties to obtain the region and name.
                let region = region(item, params)?;
                // Append the declared geometry for later containment and membership checks.
                regions.push(region);
            }
            // The only remaining checked child is the wall property, already incorporated.
            _ => {}
        }
    }
    // Keep domain and lookup data together for the shared model validator.
    Ok(Environment {
        // Mark the layout with the same supported version as the other model sections.
        schema_version: MODEL_SCHEMA_VERSION,
        // Convert the wall pair after checking that the cast is exact.
        bounds_um: bounds.map(|bound| bound as i32),
        // Each grid uses the named-field representation.
        field: None,
        // Populate the named grid list so validation selects the named-field path.
        fields: Some(fields),
        // Keep geometry with the domain where it must fit.
        regions,
    })
}

/// Lower a named scalar grid after its name has been reserved by the
/// environment. Keep transport coefficients in physical units so shared
/// validation can check them with the actual grid spacing and time step.
///
/// # Parameters
/// - `node`: Field block with required resolution, transport, and face policy.
/// - `name`: Field identity reserved by the parent scope.
/// - `params`: Compile-time parameters in canonical model units.
///
/// # Returns
/// Nodes per axis, diffusion in µm²/min, decay in min⁻¹, and the face policy.
///
/// # Errors
/// Reports missing, duplicate, or malformed properties, unsupported face
/// policies, or incompatible units.
fn field(node: &Node, name: &str, params: &Parameters) -> Result<Field, Diagnostic> {
    // Limit the block to settings that define the underlying scalar grid.
    let scope = Section::checked(
        params,
        // Keep the field block as the anchor for missing settings.
        node,
        &[
            // Grid resolution determines how many nodes sample each axis.
            word::RESOLUTION,
            // Diffusion supplies the spatial transport coefficient.
            word::DIFFUSION,
            // Decay supplies the first-order loss coefficient.
            word::DECAY,
            // The face policy applies in every condition.
            word::BOUNDARY,
        ],
        // Supplies belong to conditions, so the field schema has no child blocks.
        &[],
    )?;
    // Require an explicit face policy for every authored grid.
    let boundary = scope.required(word::BOUNDARY, Ok)?;
    // Retain the value span so an unfamiliar policy highlights its spelling.
    let (policy, span) = value(boundary)?;
    // Map only the face behaviors the shared field solver supports.
    let boundary_policy = match policy {
        // Fixed faces use a reservoir concentration supplied by the condition.
        word::FIXED_CONCENTRATION => FieldBoundaryPolicy::FixedConcentration,
        // Zero-flux faces evolve while blocking transport out of the domain.
        word::ZERO_FLUX => FieldBoundaryPolicy::ZeroFlux,
        // Unrecognized policy values cannot be represented by a grid.
        _ => {
            // Reject the policy before returning a grid definition.
            return Err(Diagnostic::new(
                // Give boundary policy failures a shared language diagnostic code.
                "INVALID_BOUNDARY_POLICY",
                // Label the supplied symbol exactly.
                span,
                // Show the author the two supported spellings.
                format!(
                    "expected {} or {}",
                    // Render the fixed-reservoir spelling from the grammar.
                    word::FIXED_CONCENTRATION,
                    // Use the same source token as the zero-flux dispatch.
                    word::ZERO_FLUX
                ),
            ));
        }
    };
    // Defer solver constraints until a time step and cube width are available.
    Ok(Field {
        // Own the identifier for condition and cell reference resolution.
        name: name.into(),
        // Require an exact integer node count for all three axes.
        resolution: scope.integer(word::RESOLUTION)?,
        // Store diffusivity in µm²/min for the validator's stability calculation.
        diffusion_um2_per_min: scope.number(word::DIFFUSION, Unit::Diffusivity)?,
        // Keep the decay constant per minute for later scaling by the time step.
        decay_per_min: scope.number(word::DECAY, Unit::InverseTime)?,
        // Retain the face behavior before reading condition-specific concentrations.
        boundary_policy,
    })
}

/// Lower a named region declared under the environment. Use the shared box or
/// sphere geometry so population checks and field node membership use the same
/// closed surfaces. Domain containment is checked by shared validation.
///
/// # Parameters
/// - `node`: Region declaration with a name, constructor, and shape-specific block.
/// - `params`: Compile-time parameters in canonical model units.
///
/// # Returns
/// A named box or sphere with world x, y, z coordinates and distances in µm.
///
/// # Errors
/// Reports a malformed region head or name, unsupported shape, or missing,
/// duplicate, or invalid property.
fn region(node: &Node, params: &Parameters) -> Result<Region, Diagnostic> {
    let (id, shape) = region_header(node)?;
    // Preserve the declared name for region lookups.
    let id = id.to_owned();
    // Select the shared geometry from the complete constructor name.
    match shape.trim() {
        // A box is defined by opposite axis-aligned corners.
        word::BOX => {
            // A box schema accepts only its two corner vectors.
            let scope = Section::checked(params, node, &[word::MIN, word::MAX], &[])?;
            // Emit the corners for validation of positive extent and domain containment.
            Ok(Region::Box {
                // Preserve the identity referenced by seed and supply blocks.
                name: id,
                // Store the lower corner in µm along x, y, and z.
                min_um: scope.vector(word::MIN, Unit::Length)?,
                // Store the matching upper corner in the same units and axis order.
                max_um: scope.vector(word::MAX, Unit::Length)?,
            })
        }
        // A sphere uses a single center and the same radius in every direction.
        word::SPHERE => {
            // Sphere membership needs only the coordinates and extent.
            let scope = Section::checked(params, node, &[word::CENTER, word::RADIUS], &[])?;
            // Emit the shared spherical geometry used for membership and containment.
            Ok(Region::Sphere {
                // Preserve the same identifier contract as for boxes.
                name: id,
                // Keep world center components in µm and x, y, z order.
                center_um: scope.vector(word::CENTER, Unit::Length)?,
                // Store the length in µm for shared validation of positive extent.
                radius_um: scope.number(word::RADIUS, Unit::Length)?,
            })
        }
        // Unknown constructors have no geometry representation in this lowering pass.
        _ => Err(unsupported(node)),
    }
}

/// Lower a named condition after the full environment has been read. Require
/// one supply per field and use each field's face policy to check its supply.
/// Keep seed overrides sparse so the same populations and IDs outlast condition changes.
///
/// # Parameters
/// - `node`: Condition block containing field-qualified supply blocks.
/// - `id`: Condition identifier already checked and reserved by the caller.
/// - `fields`: Fields in declaration order, with their shared face policies.
/// - `regions`: Declared regions available to localized supplies.
/// - `params`: Compile-time parameters in canonical model units.
///
/// # Returns
/// A condition with supplies and seed overrides keyed by declaration name.
/// Shared validation resolves both against their own ordered namespaces.
///
/// # Errors
/// Reports unsupported block forms, unknown fields, duplicate or missing supplies,
/// invalid supply settings or region references, and malformed or duplicate seed overrides.
pub(super) fn condition(
    node: &Node,
    id: &str,
    fields: &[Field],
    regions: &[Region],
    params: &Parameters,
) -> Result<Condition, Diagnostic> {
    // Supplies and seed overrides bind different namespaces within the same condition.
    let scope = Section::checked(params, node, &[], &[word::FOR, word::SEED_POPULATION])?;
    // Keep absent coordinates absent so omitted values inherit the founder declaration.
    let mut seed_overrides = BTreeMap::new();
    // Keep each supply with its heading until uniqueness checks are complete.
    let mut supplies: BTreeMap<String, (FieldSupply, &Node)> = BTreeMap::new();
    // Keep the original order for source checks and duplicate diagnostics.
    for item in scope.items {
        if keyword(item) == word::SEED_POPULATION {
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
            if seed_overrides
                .insert(
                    name.to_owned(),
                    SeedOverride {
                        center_um,
                        radius_um,
                    },
                )
                .is_some()
            {
                return Err(at(
                    item,
                    "DUPLICATE_DECLARATION",
                    format!("duplicate seed override for {name}"),
                ));
            }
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
        // Reject a second supply before an insertion can replace the first.
        if let Some((_, first)) = supplies.get(field_name) {
            // Report the duplicate on its own block.
            return Err(at(
                // The later block is the one that repeated the field.
                item,
                // Use the same code as other declaration collisions.
                "DUPLICATE_DECLARATION",
                // Include the name of the field that received two supplies.
                format!("duplicate supply for {field_name}"),
            )
            // Identify the original field supply in this condition.
            .with_related(first.span.clone(), "first declared here"));
        }
        // Attach the supply only once its face and regional settings are checked.
        supplies.insert(
            field_name.into(),
            (supply(item, field, regions, params)?, item),
        );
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
        // Publish only model data once all block locations have served their checks.
        fields: Some(
            supplies
                .into_iter()
                // The condition owns the field supply indexed by its name.
                .map(|(name, (supply, _))| (name, supply))
                // Preserve the shared model's name-keyed representation.
                .collect(),
        ),
        // Soma conditions leave contact probabilities as configured on each cell type.
        kill_probability_overrides: BTreeMap::new(),
        seed_overrides,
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
) -> Result<FieldSupply, Diagnostic> {
    // Accept base concentrations and region-qualified overrides for this grid.
    let scope = Section::checked(params, node, &[word::INITIAL, word::BOUNDARY], &[word::IN])?;
    // Match construction-time concentrations to the field's declared face behavior.
    let boundary_um = match field.boundary_policy {
        // Reservoir faces require a separate, explicit concentration.
        FieldBoundaryPolicy::FixedConcentration => {
            // Require the face value in µM for use when setting up fixed grid planes.
            Some(scope.number(word::BOUNDARY, Unit::Concentration)?)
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
    // Retain source order because later initial overrides win on overlaps.
    let mut localized = Vec::new();
    // A field can reference each region at most once per condition.
    let mut seen = DeclarationSpans::new();
    // Read only the localized child blocks so the base concentrations stay separate.
    for item in scope.items.iter().filter(|item| keyword(item) == word::IN) {
        // A local block names one region whose nodes it may affect.
        let region = named(item)?;
        // Reject an unknown region at the local block that references it.
        reference(item, region, regions.iter().map(Region::name), "region")?;
        // Detect repeats while allowing different named regions to overlap.
        unique(item, &mut seen, region)?;
        // A local block can set an initial override, a source, or both.
        let local = Section::checked(params, item, &[word::INITIAL, word::SOURCE], &[])?;
        // Preserve application order for initial overrides and summed source rates.
        localized.push(RegionalSupply {
            // Keep the name for resolution to a shared region index.
            region: region.into(),
            // An absent override leaves a node's current initial concentration in place.
            initial_um: local.optional(word::INITIAL, Unit::Concentration)?,
            // Source rates describe supply at each writable node in the region.
            source_um_per_min: local
                // Keep the rate in µM/min for later scaling by the experiment time step.
                .optional(word::SOURCE, Unit::ConcentrationRate)?
                // An omitted rate contributes zero to the sum of regional sources.
                .unwrap_or_default(),
        });
    }
    // Return the settings needed to initialize the selected field.
    Ok(FieldSupply {
        // The base concentration initializes nodes before any regional overrides.
        initial_um: scope.number(word::INITIAL, Unit::Concentration)?,
        // Reserve a separate face concentration only when the policy uses one.
        boundary_um,
        // Carry the ordered regional configuration for the runtime's grid setup.
        regions: localized,
    })
}

/// Read the region declaration name and shape before resolving its geometry.
///
/// # Parameters
/// - `node`: Parsed region with its constructor in the header.
///
/// # Returns
/// The lowercase name and the shape spelling.
///
/// # Errors
/// Reports a missing constructor separator or invalid identifier.
pub(super) fn region_header(node: &Node) -> Result<(&str, &str), Diagnostic> {
    // Isolate the part of the declaration that describes the geometry.
    let (_, head) = node
        // Use the complete header because a region includes a constructor.
        .head
        // Drop the keyword already recognized by the environment's dispatcher.
        .split_once(char::is_whitespace)
        // Let the constructor check label a keyword with no remaining header.
        .unwrap_or_default();
    // Separate the identifier from the constructor required by the region grammar.
    let (id, shape) = head.split_once(symbol::ASSIGN).ok_or_else(|| {
        // Report a missing assignment as a declaration error before inspecting geometry.
        at(
            // Label the region header and its malformed constructor syntax.
            node,
            // Distinguish the malformed header from invalid shape properties.
            "INVALID_REGION",
            // Keep the expected header consistent with the grammar constants.
            format!(
                "expected {} name {} {} or {}",
                // The declaration starts with the region keyword.
                word::REGION,
                // The separator connects the name to its constructor.
                symbol::ASSIGN,
                // One supported constructor accepts opposing corners.
                word::BOX,
                // The other accepts a center and radius.
                word::SPHERE
            ),
        )
    })?;
    // Both name registration and geometry lowering use the same header grammar.
    Ok((name(node, id.trim())?, shape.trim()))
}
