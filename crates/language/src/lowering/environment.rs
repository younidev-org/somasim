//! Lower the cubic domain, named fields, and region geometry.
//!
//! Build the environment before reading conditions so their references can be
//! checked at the source line. The model keeps field declarations in slot order
//! and regional supplies in application order. Shared validation checks domain
//! geometry and time-step-dependent stability before the runtime builds grids.

// Share the model version, declaration grammar helpers, and diagnostic anchors.
use super::{
    MODEL_SCHEMA_VERSION, at,
    expression::Parameters,
    keyword, name, named,
    section::{Section, unsupported, value},
};
// Read the parsed source and normalize quantities before model validation.
use crate::{
    Diagnostic,
    ast::Node,
    quantity::Unit,
    syntax::{symbol, word},
};
// Emit the same field and condition schema used by other model loaders.
use somasim_model::{Environment, Field, FieldBoundaryPolicy, Region};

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
