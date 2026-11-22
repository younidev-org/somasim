//! Lower fixed cell behaviors and population seeds into the shared model.
//!
//! The parent lowering pass supplies the declared field, region, and cell type
//! names so this module can check references at their source lines. It keeps the
//! order of cell field rules for shared validation and engine execution. The shared
//! validator checks physical ranges and prepares field responses for execution.

// Use the same name, reference, shape, and diagnostic helpers as other declarations.
use super::{
    DeclarationSpans, at,
    expression::{self, Parameters},
    keyword, name, named, reference,
    section::{Section, unsupported, value},
};
// Read parsed children and convert authored literal units through the language schema.
use crate::{
    Diagnostic,
    ast::{Body, Node},
    quantity::{Unit, quantity},
    syntax::word,
};
// Emit the shared engine-independent structures.
use somasim_model::{
    CellType, Chemotaxis, Division, Field, FieldResponse, Interaction, Population, Region,
};

/// Lower a concrete cell type once all field and cell type names are known.
/// Keep field responses in authored order and leave numerical limits and
/// cross-behavior prerequisites to shared validation.
///
/// # Parameters
/// - `node`: Declaration with fixed cell properties and ordered field rules.
/// - `id`: Cell type name already checked and reserved by the caller.
/// - `fields`: Declared fields in model order, available to chemotaxis and responses.
/// - `types`: Complete cell type namespace, including forward contact targets.
/// - `params`: Compile-time parameters in canonical model units.
///
/// # Returns
/// A shared cell type with all distances in µm and volume growth in µm³/min.
///
/// # Errors
/// Reports unsupported behavior, missing or malformed values, duplicate blocks,
/// or unresolved references.
pub(super) fn cell(
    node: &Node,
    id: &str,
    fields: &[Field],
    types: &DeclarationSpans,
    params: &Parameters,
) -> Result<CellType, Diagnostic> {
    // Check child forms before extracting properties so unfamiliar behavior fails at its source.
    let scope = Section::checked(
        params,
        // Retain the declaration as the anchor for any missing property.
        node,
        &[
            // Initial size is the one required cell size property.
            word::DIAMETER,
            // Undirected motion uses a distance per transition.
            word::MOVEMENT_PER_STEP,
            // Growth uses a volume rate so the runtime can scale it by the time step.
            word::GROWTH,
            // The size threshold controls whether division is enabled.
            word::DIVIDE_AT,
        ],
        &[
            // A separate block can configure the event once the threshold is reached.
            word::DIVISION,
            // Gradient movement has its own distance and sensing field.
            word::CHEMOTAXIS,
            // Contact rules need both a target and interaction parameters.
            word::INTERACTION,
            // A field-qualified block allows independent responses to several fields.
            word::FIELD_RULE,
        ],
    )?;
    // Establish the scalar settings before attaching the optional behavior blocks.
    let mut model = CellType {
        // Own the identifier so the model can outlive the parsed source.
        id: id.into(),
        // Store founder size in the model's canonical length unit.
        diameter_um: scope.number(word::DIAMETER, Unit::Length)?,
        // Model undirected motion separately from the chemotaxis displacement.
        movement_um: scope
            // Convert the authored displacement to µm per transition.
            .optional(word::MOVEMENT_PER_STEP, Unit::Length)?
            // A missing displacement disables undirected movement.
            .unwrap_or_default(),
        // Growth controls how much spherical volume changes.
        growth_um3_per_min: scope
            // Keep growth as a physical rate for later time-step scaling.
            .optional(word::GROWTH, Unit::VolumeRate)?
            // Omission gives zero volume change from growth.
            .unwrap_or_default(),
        // An absent threshold disables size-triggered division.
        divide_at_um: scope.optional(word::DIVIDE_AT, Unit::Length)?,
        // Preserve the runtime defaults when no division block is authored.
        division: None,
        // Gradient movement is enabled only by a complete chemotaxis block.
        chemotaxis: None,
        // Soma uses the shared named-field response representation for every field.
        oxygen: None,
        // Append responses as their blocks are read to preserve execution order.
        field_rules: Vec::new(),
        // The type has no contact rule until its interaction block is lowered.
        interaction: None,
    };
    // Keep first locations for singleton behavior headings and named field rules.
    let mut seen = DeclarationSpans::new();
    // Visit checked blocks in source order so the model retains the authored response sequence.
    for item in scope.items {
        // Scalar properties have already been incorporated into the model.
        if matches!(item.body, Body::Value(..)) {
            // Only behavior blocks need uniqueness checks and dispatch here.
            continue;
        }
        // Ignore spacing in named rule headers so the same field cannot receive two rules.
        let rule_name = if keyword(item) == word::FIELD_RULE {
            // Field names are lowercase, so their keys cannot collide with built-in behavior headings.
            named(item)?
        } else {
            // The full heading identifies a singleton behavior.
            &item.head
        };
        // Reject a repeated behavior before attaching it to the cell definition.
        super::unique(item, &mut seen, rule_name)?;
        // Match complete heads for singleton behaviors and use the keyword for named rules.
        match item.head.as_str() {
            // Division settings apply to the size-triggered event.
            word::DIVISION => {
                // Restrict the block to the ratio and direction that the model can represent.
                let block =
                    // Validate the block before looking for optional settings.
                    Section::checked(params, item, &[word::DAUGHTER_TO_PARENT_RATIO, word::AXIS], &[])?;
                // A fixed world-space direction is optional for each type.
                let axis = block
                    // Check for presence so omission retains the seeded isotropic direction.
                    .find(word::AXIS)
                    // Read three dimensionless components when a direction is given.
                    .map(|_| block.vector(word::AXIS, Unit::Scalar))
                    // Propagate malformed axes while preserving absence.
                    .transpose()?;
                // Attach event settings independently of the threshold checked by validation.
                model.division = Some(Division {
                    // Keep the authored volume split for the runtime's division event.
                    daughter_to_parent_ratio: block
                        // The ratio compares daughter volume to retained parent volume.
                        .optional(word::DAUGHTER_TO_PARENT_RATIO, Unit::Scalar)?
                        // Equal volumes are the default when the ratio is omitted.
                        .unwrap_or(1.0),
                    // The runtime uses the direction only when an explicit axis was supplied.
                    axis,
                });
            }
            // Chemotaxis needs a scalar field to provide the direction of movement.
            word::CHEMOTAXIS => {
                // Only the field name and per-step displacement are defined for this behavior.
                let block =
                    Section::checked(params, item, &[word::FIELD, word::MOVEMENT_PER_STEP], &[])?;
                // Require the field property and retain its node for reference diagnostics.
                let field_key = block.required(word::FIELD, Ok)?;
                // Use the literal field name as the lookup key.
                let (field, _) = value(field_key)?;
                // Resolve the name before the model loses its source location.
                reference(
                    // Point an unresolved name at the field property.
                    field_key,
                    // Match the authored name exactly.
                    field,
                    // Only declared scalar fields can be sensed.
                    fields.iter().map(|field| field.name.as_str()),
                    // Identify the expected namespace in the diagnostic.
                    "field",
                )?;
                // Store movement settings for the known field.
                model.chemotaxis = Some(Chemotaxis {
                    // Keep the name so the runtime can find the field slot after validation.
                    field: field.into(),
                    // The engine applies a distance in µm per step for a nonzero gradient.
                    movement_um: block.number(word::MOVEMENT_PER_STEP, Unit::Length)?,
                });
            }
            // A local interaction selects a target type and a per-neighbor removal chance.
            word::INTERACTION => {
                // Reject extra settings before extracting the supported contact rule.
                let block = Section::checked(
                    params,
                    // Anchor missing contact properties to this block.
                    item,
                    // The engine needs a target, search distance, and probability.
                    &[word::TARGET_TYPE, word::RADIUS, word::KILL_PROBABILITY],
                    // The contact configuration has no nested declarations.
                    &[],
                )?;
                // Retain the declaring property so an unknown type can be located in source.
                let target_key = block.required(word::TARGET_TYPE, Ok)?;
                // Read the authored identifier as the reference name.
                let (target, _) = value(target_key)?;
                // The complete type namespace allows a target declared later in the file.
                reference(
                    // Label the property that names the target.
                    target_key,
                    // Use the exact name the contact rule will carry.
                    target,
                    // Search cell types independently of population and field names.
                    types.keys().map(String::as_str),
                    // Distinguish unknown cell types from other unresolved references.
                    "cell type",
                )?;
                // Attach the name and numeric settings that shared validation will resolve.
                model.interaction = Some(Interaction {
                    // Preserve a type reference independently of which populations use it.
                    target_type: target.into(),
                    // Store the neighborhood search radius in µm.
                    radius_um: block.number(word::RADIUS, Unit::Length)?,
                    // Use a dimensionless probability for each eligible neighbor per step.
                    kill_probability: block.number(word::KILL_PROBABILITY, Unit::Scalar)?,
                });
            }
            // A field-rule head includes a name, so its leading keyword selects the schema.
            _ if keyword(item) == word::FIELD_RULE => {
                // Append the checked rule so later validation sees the authored sequence.
                model
                    .field_rules
                    .push(field_rule(item, rule_name, fields, params)?);
            }
            // Reject any block whose complete head cannot configure a supported behavior.
            _ => return Err(unsupported(item)),
        }
    }
    // Publish the complete model type only after every behavior has lowered successfully.
    Ok(model)
}

/// Lower one field response after the environment's fields are known. Preserve
/// the exchange dimension so shared validation can use the field's grid spacing
/// and the experiment time step to obtain concentration changes per step.
///
/// # Parameters
/// - `node`: Rule head and child properties associated with one field.
/// - `field`: Field name parsed from the rule heading.
/// - `fields`: Declared fields in model order, used to check the rule's target.
/// - `params`: Compile-time parameters in canonical model units.
///
/// # Returns
/// A response with each supplied exchange expressed in µM/min or fmol/min
/// and the optional thresholds expressed in µM.
///
/// # Errors
/// Reports an unknown field name, unsupported or duplicate properties, or
/// incompatible units.
fn field_rule(
    node: &Node,
    field: &str,
    fields: &[Field],
    params: &Parameters,
) -> Result<FieldResponse, Diagnostic> {
    // Check the field name while the response block can still label the use site.
    reference(
        // Anchor an unknown target to the block that names it.
        node,
        // Check the same name that the model response will carry.
        field,
        // The environment field namespace is shared across cell behaviors.
        fields.iter().map(|field| field.name.as_str()),
        // Include the expected namespace in the diagnostic.
        "field",
    )?;
    // Only literal exchange rates and concentration thresholds lower into a field response.
    let scope = Section::checked(
        params,
        // Use this rule as the source anchor for the checked block.
        node,
        &[
            // Uptake and release are independent rates.
            word::CONSUME,
            // The same two dimensions apply to secretion.
            word::SECRETE,
            // Arrest has its own concentration threshold.
            word::ARREST_BELOW,
            // Death has a separate concentration threshold.
            word::DIE_BELOW,
        ],
        // Nested behavior has no field-response representation.
        &[],
    )?;
    // Read either exchange property with the same unit and omission rules.
    let exchange = |key| -> Result<[Option<f64>; 2], Diagnostic> {
        // A missing property supplies neither kind of exchange rate.
        let Some(item) = scope.find(key) else {
            // Leave both model slots unspecified to preserve the default exchange.
            return Ok([None; 2]);
        };
        // Keep the original value range for a dimension or literal error.
        let (text, span) = value(item)?;
        // Keep fixed literal conversion bit-for-bit compatible, then resolve a
        // general expression only once so contextual diagnostics survive.
        if let Some(rate) = quantity(text, Unit::ConcentrationRate) {
            return Ok([Some(rate), None]);
        }
        if let Some(rate) = quantity(text, Unit::AmountRate) {
            return Ok([None, Some(rate)]);
        }
        let rate = expression::initializer(item, params)?;
        use somasim_model::rules::{Value, ValueType};
        match (rate.value, rate.ty) {
            (Value::Scalar(rate), ValueType::Scalar(dimension))
                if dimension == expression::property_dimension(Unit::ConcentrationRate) =>
            {
                Ok([Some(rate), None])
            }
            (Value::Scalar(rate), ValueType::Scalar(dimension))
                if dimension == expression::property_dimension(Unit::AmountRate) =>
            {
                Ok([None, Some(rate)])
            }
            _ => Err(Diagnostic::new(
                "INVALID_UNIT",
                span,
                format!("expected concentration or amount per time for {key}"),
            )),
        }
    };
    // Keep uptake's optional concentration and amount settings in their respective slots.
    let [consume_um_per_min, consume_fmol_per_min] = exchange(word::CONSUME)?;
    // Use the same slot order for release so independent rate dimensions are preserved.
    let [secrete_um_per_min, secrete_fmol_per_min] = exchange(word::SECRETE)?;
    // Build the response without converting rates to per-step effects at this layer.
    Ok(FieldResponse {
        // Retain the name so validation can determine the matching field index and spacing.
        field: field.into(),
        // Store uptake given as concentration change per minute.
        consume_um_per_min,
        // Store uptake given as amount per minute.
        consume_fmol_per_min,
        // Store release given as concentration change per minute.
        secrete_um_per_min,
        // Store release given as amount per minute.
        secrete_fmol_per_min,
        // Absence leaves this rule without a growth-arrest threshold.
        arrest_below_um: scope.optional(word::ARREST_BELOW, Unit::Concentration)?,
        // Absence leaves this rule without a concentration-triggered removal threshold.
        die_below_um: scope.optional(word::DIE_BELOW, Unit::Concentration)?,
    })
}

/// Lower a seed distribution after environment regions are declared. Resolve the
/// optional region at its source line and retain the seed sphere for shared
/// validation of domain and region containment.
///
/// # Parameters
/// - `node`: `POPULATION name OF type` with literal seeding settings.
/// - `regions`: Declared regions available to constrain the seed sphere.
/// - `params`: Compile-time parameters in canonical model units.
///
/// # Returns
/// The named population, selected type, founder count, and seed sphere in µm.
/// The caller resolves the type against the complete namespace.
///
/// # Errors
/// Reports malformed headers, unknown regions, and invalid settings.
pub(super) fn population(
    node: &Node,
    regions: &[Region],
    params: &Parameters,
) -> Result<Population, Diagnostic> {
    let (id, cell_type) = population_header(node)?;
    // Accept only the literal seed geometry, founder count, and optional region reference.
    let scope = Section::checked(
        params,
        // Missing seed settings are labeled on the population block.
        node,
        // The sphere is required even when a region is supplied.
        &[word::COUNT, word::CENTER, word::RADIUS, word::REGION],
        // The seed schema has no nested declarations.
        &[],
    )?;
    // A population may additionally restrict its seed sphere to a region.
    let region = scope
        // Look for an additional region constraint only when authored.
        .find(word::REGION)
        // Resolve the optional region while its property node is available.
        .map(|key| {
            // Use the value as a region name.
            let (region, _) = value(key)?;
            // Report unknown regions on the statement that names them.
            reference(key, region, regions.iter().map(Region::name), "region")?;
            // Own the name for later geometry validation.
            Ok::<_, Diagnostic>(region.to_owned())
        })
        // Propagate an invalid supplied reference and retain omission as an empty option.
        .transpose()?;
    // Keep the seed description for shared validation and the runtime's seeded sampler.
    Ok(Population {
        // Validate the population namespace spelling before handing it back to the caller.
        id: id.into(),
        // Validate the spelling now so the caller can resolve the type after all declarations.
        cell_type: cell_type.into(),
        // Read an exact founder count so no fractional setting can be truncated.
        count: scope.integer(word::COUNT)?,
        // Keep the center in world x, y, z order, measured in µm.
        center_um: scope.vector(word::CENTER, Unit::Length)?,
        // This radius bounds founder centers. Region validation also accounts for cell radius.
        radius_um: scope.number(word::RADIUS, Unit::Length)?,
        // When present, add the region containment check in shared validation.
        region,
    })
}

/// Read a population's declaration name and referenced type for name checks and lowering.
///
/// # Parameters
/// - `node`: Parsed population declaration.
///
/// # Returns
/// The population name and its cell type reference.
///
/// # Errors
/// Reports a malformed header or invalid identifier.
pub(super) fn population_header(node: &Node) -> Result<(&str, &str), Diagnostic> {
    // A bounded header form identifies the population and the type shared by its founders.
    let words: Vec<_> = node.head.split_whitespace().collect();
    // Require both names and the connector, with no additional header clauses.
    let [word::POPULATION, id, word::OF, cell_type] = words.as_slice() else {
        // Report the shape failure on the header before checking properties.
        return Err(at(
            // The malformed head occupies the declaration's source line.
            node,
            // Identify the population-specific header error.
            "INVALID_POPULATION",
            // Render the accepted form using the shared grammar keywords.
            format!("expected {} name {} cell_type", word::POPULATION, word::OF),
        ));
    };
    // Validate both names with the shared lowercase identifier contract.
    Ok((name(node, id)?, name(node, cell_type)?))
}
