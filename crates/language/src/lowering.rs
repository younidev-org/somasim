//! Lower standalone Soma source into the shared typed model.
//!
//! Parsing reconstructs ordered declarations and source spans. Lowering checks each block
//! against the executable grammar, compiles expressions in canonical units, and resolves
//! references while their source locations are still available. The shared validator checks
//! numerical ranges and solver constraints before a run can construct a world.
//!
//! Environment dependencies and type names are collected before the declarations that need
//! them. The model retains authored type and population order for runtime slots and seeded
//! founder placement. The runtime selects the first authored condition when no name is supplied.

// Lower the cell and population declarations against the known environment and types.
mod cells;
mod compact;
// Flatten condition inheritance before runtime validation.
mod condition;
// Resolve geometry and fields before checking their references.
mod environment;
// Compile authored rules and completed-state selectors against shared slots.
mod expression;
// Bind saved measurements without mutating the rules they observe.
mod measurements;
// Flatten inheritance before the runtime reads concrete definitions.
mod rules;
// Share block shape, property, and source-diagnostic handling across lowering passes.
mod section;

// Read parsed source shapes and use the language's shared spellings and dimensions.
use crate::{
    Diagnostic,
    ast::Node,
    parser::parse,
    quantity::Unit,
    syntax::{symbol, word},
};
// Delegate cell mechanisms and founder placement to their lowerers.
use cells::{population, population_header};
// Delegate domain geometry and per-condition field settings to their lowerers.
use environment::{environment, region_header};
// Keep top-level dispatch and diagnostics consistent with nested declarations.
use section::{Section, at, keyword, unsupported, value};
// Emit the shared model so both input formats reach the same validator.
use somasim_model::{Cells, Experiment, Model, SphericalMechanics};
// Index names independently of author order and carry original bytes as a half-open range.
use std::{collections::HashMap, ops::Range};

/// Version of the shared model schema accepted by the existing validator.
const MODEL_SCHEMA_VERSION: u32 = 1;

/// Maximum unresolved declarations on one forward-resolution stack. A bounded
/// stack lets Studio report a diagnostic while a long dependency chain is edited.
const MAX_PENDING_DECLARATIONS: usize = 32;

/// First declaration span for each name in one namespace. Use this to report
/// collisions while model vectors keep their original declaration order.
type DeclarationSpans = HashMap<String, Range<usize>>;

/// Lowered model with the source location needed to report shared transport
/// validation errors. The span belongs to the same source used for lowering.
// Keep the model and span inspectable together in diagnostic-aware callers and tests.
#[derive(Debug)]
pub struct SpannedModel {
    /// Typed declarations ready for shared numerical validation.
    pub model: Model,
    /// Half-open UTF-8 byte range of the experiment's assigned transition interval.
    pub time_step_span: Range<usize>,
}

/// Translate the standalone source for callers that only need typed model inputs.
/// References can point to later declarations and model vectors keep author order.
///
/// # Parameters
/// - `source`: A complete UTF-8 model. Diagnostic spans are byte ranges in this text.
///
/// # Returns
/// A typed model with source units converted and capabilities inferred. Pass it
/// through shared validation before constructing a world.
///
/// # Errors
/// Returns the first source diagnostic encountered for invalid syntax, declaration
/// shapes, units, names, references, or unsupported constructs.
pub fn parse_model(source: &str) -> Result<Model, Diagnostic> {
    // Share lowering with diagnostic-aware callers so both paths interpret source identically.
    parse_model_with_spans(source).map(|parsed| parsed.model)
}

/// Translate the executable subset and retain the authored time step location.
/// Use this when running shared numerical validation and presenting errors
/// against the same buffer.
///
/// # Parameters
/// - `source`: A complete standalone UTF-8 model.
///
/// # Returns
/// The lowered model and the original source range of its time step value.
///
/// # Errors
/// Returns the first source diagnostic for invalid syntax, declarations, units,
/// names, references, or unsupported constructs.
pub fn parse_model_with_spans(source: &str) -> Result<SpannedModel, Diagnostic> {
    // This entry point preserves the first-diagnostic contract for existing callers.
    parse_model_with_diagnostics(source)
        // Each error path returns at least one diagnostic.
        .map_err(|mut diagnostics| diagnostics.remove(0))
}

/// Parse a standalone model for a caller that can present several diagnostics.
/// Lowering starts only when the complete source structure is usable.
///
/// # Parameters
/// - `source`: Complete or partially authored UTF-8 document.
///
/// # Returns
/// The typed model and original source range of its time step value.
///
/// # Errors
/// Returns one lexical or lowering error, or all recovered structural errors
/// in source order. The diagnostic list always contains at least one entry.
pub fn parse_model_with_diagnostics(source: &str) -> Result<SpannedModel, Vec<Diagnostic>> {
    // Structural recovery must finish before model checks can rely on complete declarations.
    let nodes = parse(source)?;
    // Lower only valid trees and retain the first semantic diagnostic on failure.
    compact::expand(nodes)
        .and_then(|(nodes, combined)| lower(&nodes, source.len(), combined))
        .map_err(|diagnostic| vec![diagnostic])
}

/// Check the model-wide namespace before resolving any references. Scan in authored order
/// so a cross-kind collision labels the later declaration and points to the original.
///
/// # Parameters
/// - `nodes`: Top-level declarations in source order.
///
/// # Returns
/// Success once all model-level declaration names are unique.
///
/// # Errors
/// Reports an invalid declaration header or an identifier already declared in the model.
fn check_declaration_names(nodes: &[Node]) -> Result<(), Diagnostic> {
    let mut seen = DeclarationSpans::new();
    for node in nodes {
        // Only definition sites reserve names. Field rules, supplies, and OF are references.
        match keyword(node) {
            word::AGENT | word::CELL => unique(node, &mut seen, rules::header(node)?.0)?,
            word::CONDITION => unique(node, &mut seen, condition::header(node)?.0)?,
            word::POPULATION => unique(node, &mut seen, population_header(node)?.0)?,
            word::ENVIRONMENT if node.head == word::ENVIRONMENT => {
                // Fields and regions are model-level names declared inside the environment.
                for item in Section::body(node)? {
                    match keyword(item) {
                        word::FIELD => unique(item, &mut seen, named(item)?)?,
                        word::REGION => unique(item, &mut seen, region_header(item)?.0)?,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Lower a complete source tree and retain the time step value for the shared validator.
///
/// # Parameters
/// - `nodes`: Structurally valid top-level nodes in source order.
/// - `source_end`: Byte length of the original source for missing-declaration labels.
///
/// # Returns
/// The typed model with its source span metadata.
///
/// # Errors
/// Returns the first invalid declaration, unsupported construct, or invalid
/// model value encountered during lowering.
fn lower(nodes: &[Node], source_end: usize, combined: bool) -> Result<SpannedModel, Diagnostic> {
    // Use the same end-of-source offset for every missing top-level declaration.
    let singleton = |name| singleton(nodes, name, source_end);
    // Register declarations in source order before resolving typed references.
    check_declaration_names(nodes)?;
    let bindings = nodes
        .iter()
        .any(|node| node.head == word::PARAMETERS)
        .then(|| singleton(word::PARAMETERS))
        .transpose()?;
    let params = expression::parameters(bindings, nodes)?;
    // Resolve fields and regions first so their users can precede them in the document.
    let environment = environment(singleton(word::ENVIRONMENT)?, &params)?;
    // Treat omitted field storage as an empty namespace during reference checks.
    let fields = environment.fields.as_deref().unwrap_or_default();
    // Hold population declarations and their source nodes until references are checked.
    let mut populations = Vec::new();
    // Keep type membership independent of the vector used for authored order.
    let mut seen_types = DeclarationSpans::new();
    // Resolve all type names first so inheritance and authored targets can refer forward.
    for node in nodes
        .iter()
        .filter(|node| matches!(keyword(node), word::AGENT | word::CELL))
    {
        seen_types.insert(rules::header(node)?.0.into(), node.span.clone());
    }
    let measurement_node = nodes
        .iter()
        .any(|node| node.head == word::MEASUREMENTS)
        .then(|| singleton(word::MEASUREMENTS))
        .transpose()?;
    let needs_predicates = match measurement_node {
        Some(node) => Section::body(node)?
            .iter()
            .any(|item| measurements::has_predicate(item)),
        None => false,
    };
    let (types, mut program) = rules::lower(nodes, fields, &params, &seen_types, needs_predicates)?;
    program.controls.clone_from(&params.controls);
    // Traverse the parsed declarations in order so vector slots follow the source.
    for node in nodes {
        // Dispatch on the first word and leave the complete header to each lowerer.
        match keyword(node) {
            // The complete type table is already resolved.
            word::AGENT | word::CELL | word::FUNCTION => {}
            // Founder settings depend on known regions and retain their cell type by name.
            word::POPULATION => {
                // Lower placement against the resolved geometry before checking type references.
                let population = population(node, &environment.regions, &params)?;
                // Save the use-site node until the separate reference pass.
                populations.push((node, population));
            }
            // Conditions are resolved together so a child can precede its parent.
            word::CONDITION | word::ENUM => {}
            // Dedicated singleton lookups handle these declarations and their children.
            word::ENVIRONMENT | word::EXPERIMENT | word::MEASUREMENTS | word::PARAMETERS | word::CONTROLS
                // Extra header text would otherwise bypass those exact-name lookups.
                if node.head == keyword(node) => {}
            // Reject source forms that have no top-level lowering path.
            _ => return Err(unsupported(node)),
        }
    }
    // Keep the authored order after flattening each condition's inherited settings.
    let mut conditions = condition::lower(nodes, &environment, &params)?;
    if combined {
        // The single authored condition is a template, not an additional experiment.
        conditions.remove(0);
    }
    // Validate populations in source order against the complete type namespace.
    for (node, population) in &populations {
        // Resolve each founder type while the population's source span is still available.
        reference(
            // An unknown type belongs to the population that requests it.
            node,
            // Lowering has already parsed the type name from the population header.
            &population.cell_type,
            // The name index includes types declared later in the document.
            seen_types.keys().map(String::as_str),
            // Distinguish this namespace from population, region, and field references.
            "agent type",
        )?;
        if program
            .types
            .iter()
            .any(|ty| ty.id == population.cell_type && ty.is_abstract)
        {
            return Err(at(
                node,
                "ABSTRACT_TYPE",
                format!("cannot seed abstract type {}", population.cell_type),
            ));
        }
    }
    let measurements = match measurement_node {
        Some(node) => measurements::lower(
            node,
            &populations,
            &types,
            &environment.regions,
            fields,
            &program,
            |text, span, slot| rules::predicate(text, span, slot, &program, fields, &params),
        )?,
        None => Vec::new(),
    };
    // Build the cell model after completing the reference checks for cells and measurements.
    let cells = Cells {
        // Identify the shared schema used by the validator.
        schema_version: MODEL_SCHEMA_VERSION,
        // Retain authored cell type order for shared model indexing.
        types,
        // Retain authored population order for population indexing and seeded placement.
        populations: populations
            // Move owned population records into the typed model.
            .into_iter()
            // Discard source nodes now that their type references have been checked.
            .map(|(_, population)| population)
            // Preserve the traversal order when building the model's vector.
            .collect(),
    };
    // A run has one experiment that supplies its execution and sampling settings.
    let node = singleton(word::EXPERIMENT)?;
    // Reject unknown and repeated settings before converting their assigned values.
    let scope = Section::checked(
        &params,
        // Label the experiment heading if the declaration body has the wrong form.
        node,
        // Each allowed setting is a singleton scalar with no execution defaults here.
        &[
            // The seed fixes the run's random stream.
            word::SEED,
            // The thread count determines the requested concurrency.
            word::THREADS,
            // Select the overlap solver explicitly so changing workers cannot change trajectories.
            word::SNAPSHOT_CONTACTS,
            // The time step determines the physical duration of each transition.
            word::TIME_STEP,
            // The step count sets the run's length in transitions.
            word::STEPS,
            // The sampling interval controls when completed states are recorded.
            word::SNAPSHOT_INTERVAL,
        ],
        // The preset mechanics block is optional. Conditions have separate declarations.
        &[word::SPHERICAL_MECHANICS],
    )?;
    // Combine execution settings with the capabilities implied by the lowered cells.
    let experiment = Experiment {
        // Declare the same experiment schema as the shared model input.
        schema_version: MODEL_SCHEMA_VERSION,
        // Read the exact seed so the engine initializes the intended stream.
        seed: scope.integer(word::SEED)?,
        // Only an explicit Threads assignment limits the available CPU budget.
        threads: scope
            .find(word::THREADS)
            .map(|_| scope.integer(word::THREADS))
            .transpose()?,
        // Normalize the solver's transition interval to minutes.
        time_step_min: scope.number(word::TIME_STEP, Unit::Time)?,
        // Store the run length as a count of whole transitions.
        steps: scope.integer(word::STEPS)?,
        // Store the sampling frequency as an interval in whole transitions.
        snapshot_interval: scope.integer(word::SNAPSHOT_INTERVAL)?,
        // Supply the validator's feature declarations without a separate source list.
        capabilities: capabilities(&cells),
        // Omission preserves numerical replay for existing positional models.
        spherical_mechanics: spherical_mechanics(scope)?,
        // Keep the overlap solver choice separate from the worker budget.
        snapshot_contacts: snapshot_contacts(scope)?,
        // Carry named conditions in source order so the first is the default.
        conditions,
    };
    // Reuse the checked assignment so the diagnostic can label only its original value bytes.
    let (_, time_step_span) = scope.required(word::TIME_STEP, value)?;
    // Let the caller run the shared validator and correlate transport errors with the source.
    Ok(SpannedModel {
        // Carry all declarations through the ordinary model boundary.
        model: Model {
            // Carry geometry, fields, and regions into shared numerical validation.
            environment,
            // Carry the ordered type and founder settings together.
            cells,
            rules: program,
            measurements,
            // Carry run settings and conditions alongside their referenced declarations.
            experiment,
        },
        // Keep diagnostic metadata outside the source-independent model.
        time_step_span,
    })
}

/// Read the optional snapshot overlap setting while preserving the ordered default.
///
/// # Parameters
/// - `scope`: Checked experiment properties and parameter environment.
///
/// # Returns
/// Whether the model explicitly selects snapshot overlap relaxation.
///
/// # Errors
/// Reports a malformed or non-Boolean setting.
fn snapshot_contacts(scope: Section<'_>) -> Result<bool, Diagnostic> {
    // Existing models without this setting preserve the ordered solver.
    let Some(node) = scope.find(word::SNAPSHOT_CONTACTS) else {
        return Ok(false);
    };
    // Allow the same compile-time Boolean expressions as other configuration.
    match expression::initializer(node, scope.params)?.value {
        somasim_model::rules::Value::Bool(enabled) => Ok(enabled),
        _ => Err(at(
            node,
            "TYPE_MISMATCH",
            "SnapshotContacts requires a Boolean",
        )),
    }
}

/// Select the bundled model-unit force law without exposing uncalibrated physical coefficients.
///
/// # Parameters
/// - `experiment`: Checked experiment containing zero or one mechanics blocks.
///
/// # Returns
/// Preset settings plus the length-valued overrides, or no solver change.
///
/// # Errors
/// Reports duplicate blocks, malformed headers, and invalid length properties.
fn spherical_mechanics(experiment: Section<'_>) -> Result<Option<SphericalMechanics>, Diagnostic> {
    // Accept a single well-formed block so later declarations cannot replace the solver.
    let mut blocks = experiment
        .items
        .iter()
        .filter(|node| keyword(node) == word::SPHERICAL_MECHANICS);
    let Some(node) = blocks.next() else {
        return Ok(None);
    };
    if node.head != word::SPHERICAL_MECHANICS {
        return Err(unsupported(node));
    }
    if let Some(duplicate) = blocks.next() {
        return Err(at(
            duplicate,
            "DUPLICATE_DECLARATION",
            "mechanics block appears twice",
        )
        .with_related(node.span.clone(), "first declared here"));
    }
    // Length properties have an established engine conversion. Force coefficients stay in the preset.
    let scope = Section::checked(
        experiment.params,
        node,
        &[word::INTERACTION_MARGIN, word::MAX_DISPLACEMENT],
        &[],
    )?;
    Ok(Some(SphericalMechanics {
        // Resolve the engine's versioned default preset during shared validation.
        preset: None,
        // Let omission retain the preset's shell thickness.
        interaction_margin_um: scope.optional(word::INTERACTION_MARGIN, Unit::Length)?,
        // Keep these in the bundled model-force basis.
        repulsion: None,
        attraction: None,
        // Zero adherence admits all nonzero net forces.
        adherence: 0.0,
        // Require an explicit geometric displacement limit.
        max_displacement_um: scope.number(word::MAX_DISPLACEMENT, Unit::Length)?,
    }))
}

/// Infer capability declarations for the shared validator once the cell definitions
/// have been lowered. Each supported behavior contributes at most one capability,
/// regardless of how many cell types use it.
///
/// # Parameters
/// - `cells`: Lowered type and population definitions. Check all type declarations,
///   including any without a founder population.
///
/// # Returns
/// Owned capability names in fixed order, including the required defaults.
fn capabilities(cells: &Cells) -> Vec<String> {
    // Inspect definitions even when a type has no founders in the run.
    let types = &cells.types;
    // An interaction needs both neighborhood lookup and cell removal capabilities.
    let interactions = types.iter().any(|cell| cell.interaction.is_some());
    // Evaluate one predicate per capability to keep both order and uniqueness stable.
    [
        // The shared validator requires mechanics for every domain.
        ("mechanics", true),
        // The shared validator requires diffusion in every environment.
        ("diffusion", true),
        (
            // Directed and isotropic motion share the same capability.
            "movement",
            // Check the full definition list for either form of movement.
            types
                // Borrow each definition because the model still owns their behavior settings.
                .iter()
                // Zero random movement can still accompany a chemotaxis rule.
                .any(|cell| cell.movement_um > 0.0 || cell.chemotaxis.is_some()),
        ),
        (
            // Volume growth is optional and has its own capability.
            "growth",
            // A positive volumetric rate requests the growth behavior.
            types.iter().any(|cell| cell.growth_um3_per_min > 0.0),
        ),
        (
            // Division has a separate capability from growth.
            "division",
            // A configured diameter threshold can activate the division rule.
            types.iter().any(|cell| cell.divide_at_um.is_some()),
        ),
        (
            // Field exchange and thresholds are covered by one capability.
            "field_response",
            // Any field rule requires support even if some of its terms are omitted.
            types.iter().any(|cell| !cell.field_rules.is_empty()),
        ),
        // One interaction definition is enough to require neighborhood processing.
        ("local_interactions", interactions),
        (
            // Both lethal interactions and field thresholds use the removal path.
            "death",
            // Interaction validation requires death capability whenever the rule exists.
            interactions
                // Without interactions, scan field responses for a lethal threshold.
                || types.iter().any(|cell| {
                    // Consider every field rule because each targets a separate field.
                    cell.field_rules
                        // Borrow the thresholds while evaluating the capability predicate.
                        .iter()
                        // Arrest-only or exchange-only rules do not require cell removal.
                        .any(|rule| rule.die_below_um.is_some())
                }),
        ),
    ]
    // Traverse the table in declaration order so capability output is reproducible.
    .into_iter()
    // Omit unused optional behavior flags from the run's declared capabilities.
    .filter(|(_, enabled)| *enabled)
    // Give the shared model owned names independent of this lookup table.
    .map(|(name, _)| name.into())
    // Store the filtered names as required by the shared validator.
    .collect()
}

/// Find a document-level declaration that must occur exactly once. Use this for
/// headings with no attached identifier so a longer head cannot satisfy the lookup.
///
/// # Parameters
/// - `nodes`: Top-level nodes in authored order.
/// - `name`: Complete declaration heading to match verbatim.
/// - `end`: Source length in bytes for a zero-width missing-declaration label.
///
/// # Returns
/// The unique node borrowed from `nodes`.
///
/// # Errors
/// Reports a missing declaration at the end of the source or a duplicate at its
/// first additional occurrence.
fn singleton<'a>(nodes: &'a [Node], name: &str, end: usize) -> Result<&'a Node, Diagnostic> {
    // Use complete headings so named declarations cannot satisfy a singleton lookup.
    let mut matching = nodes.iter().filter(|node| node.head == name);
    // Point at end of input when there is no header to label.
    let existing = matching.next().ok_or_else(|| {
        // Keep the diagnostic span on the source boundary without inventing a token.
        Diagnostic::new("MISSING_DECLARATION", end..end, format!("expected {name}"))
    })?;
    // The next match is the first line that violates the singleton rule.
    if let Some(duplicate) = matching.next() {
        // Label the extra declaration, preserving the earlier line as the original.
        return Err(at(
            // Point to the offending header in source order.
            duplicate,
            // Keep duplicate declaration diagnostics consistent across scopes.
            "DUPLICATE_DECLARATION",
            // Identify the singleton by its exact authored keyword.
            format!("{name} already declared"),
        )
        // Name the original header without changing which line caused the error.
        .with_related(existing.span.clone(), "first declared here"));
    }
    // Hand the sole declaration to the lowerer that understands its body.
    Ok(existing)
}

/// Read the sole name in a named declaration header after dispatch has recognized
/// its keyword. Pass the entire remaining text through name validation so extra
/// tokens are diagnosed at the declaration.
///
/// # Parameters
/// - `node`: Declaration using the keyword followed by one identifier.
///
/// # Returns
/// The validated identifier borrowed from the node's header.
///
/// # Errors
/// Reports an absent, malformed, or extra token.
fn named(node: &Node) -> Result<&str, Diagnostic> {
    // Borrow the complete header suffix so validation sees extra words.
    let candidate = node
        // The parser stores the keyword and name together in the header.
        .head
        // Treat whitespace after the keyword as the delimiter.
        .split_once(char::is_whitespace)
        // Send a missing suffix through the same identifier diagnostic.
        .map_or("", |(_, name)| name.trim());
    // Enforce one consistent name syntax for every named declaration.
    name(node, candidate)
}

/// Validate a trimmed name before using it as a namespace key. The current syntax
/// requires an ASCII lowercase initial letter and limits the total byte length.
///
/// # Parameters
/// - `node`: Declaration whose span to label if the name is invalid.
/// - `text`: Trimmed candidate borrowed from an authored header.
///
/// # Returns
/// The original identifier slice for exact namespace lookup.
///
/// # Errors
/// Reports invalid case, characters, reserved words, or length.
fn name<'a>(node: &Node, text: &'a str) -> Result<&'a str, Diagnostic> {
    // Use the shared byte limit so all identifier checks enforce the same bound.
    let valid = text.len() <= word::MAX_IDENTIFIER_BYTES
        // An initial ASCII lowercase letter also rules out the empty string.
        && text.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        // Validate the full suffix so embedded whitespace or trailing tokens are rejected.
        && text.chars().all(|ch| {
            // Preserve lowercase ASCII spelling throughout the identifier.
            ch.is_ascii_lowercase()
                // Digits are allowed after the initial letter has been checked.
                || ch.is_ascii_digit()
                // Accept only the two separators defined for source identifiers.
                || matches!(ch, symbol::UNDERSCORE | symbol::MINUS)
        })
        // Keep reserved literal and predicate spellings out of the identifier namespace.
        && !matches!(text, word::TRUE | word::FALSE | word::EXISTS);
    // Use the same borrowed name for registration and later exact comparisons.
    if valid {
        // Preserve authored spelling without case folding or allocating a new string.
        Ok(text)
    // All syntax violations share one source-level diagnostic.
    } else {
        // Report the invalid declaration instead of inserting a noncanonical key.
        Err(at(
            // Highlight the declaration that supplied this identifier.
            node,
            // Preserve one identifier error code across declaration kinds.
            "INVALID_NAME",
            // Include the full candidate so extra whitespace and tokens remain visible.
            format!("expected a lowercase identifier, got {text:?}"),
        ))
    }
}

/// Reserve a validated name and its first location in the declaration's
/// namespace. Keep the original range so a collision can show both declarations.
///
/// # Parameters
/// - `node`: Declaration using the name.
/// - `seen`: First source range recorded for each name in this namespace.
/// - `name`: Validated identifier to reserve.
///
/// # Returns
/// Success after adding the first occurrence to `seen`.
///
/// # Errors
/// Reports a duplicate at the later declaration with a related span at the first.
fn unique(node: &Node, seen: &mut DeclarationSpans, name: &str) -> Result<(), Diagnostic> {
    // Look up the prior declaration before inserting so the first range remains available.
    if let Some(first) = seen.get(name) {
        // Reject the duplicate before the caller adds it to the model.
        return Err(at(
            // Highlight the declaration that repeated the name.
            node,
            // Identify the failed namespace rule in a stable way.
            "DUPLICATE_DECLARATION",
            // Include the exact name that would make references ambiguous.
            format!("{name} already declared in this scope"),
        )
        // Point at the first declaration in this namespace.
        .with_related(first.clone(), "first declared here"));
    }
    // Keep the first location for later collisions while letting the caller retain authored order.
    seen.insert(name.into(), node.span.clone());
    // A unique name can proceed to model construction.
    Ok(())
}

/// Check a source reference after the expected namespace is available. This records
/// an unresolved target while the use site still has its original span.
///
/// # Parameters
/// - `node`: Source declaration or property containing the reference.
/// - `name`: Authored target name, compared exactly.
/// - `known`: Iterator over names available in the expected namespace.
/// - `kind`: Human-readable namespace label for diagnostics.
///
/// # Returns
/// Success when a matching name exists. The caller retains its original name.
///
/// # Errors
/// Reports an unresolved reference on the supplied use-site node.
fn reference<'a>(
    node: &Node,
    name: &str,
    mut known: impl Iterator<Item = &'a str>,
    kind: &str,
) -> Result<(), Diagnostic> {
    // Match the whole name so missing targets cannot bind to similar declarations.
    if known.any(|candidate| candidate == name) {
        // The runtime model can carry this validated target by name.
        Ok(())
    // Missing names must be diagnosed while the use-site span is available.
    } else {
        // Include both the namespace and spelling to explain what failed to resolve.
        Err(at(
            // Use the span of the reference because the target has no source node.
            node,
            // Share one stable code across all namespaces.
            "UNKNOWN_REFERENCE",
            // Tell the author which kind of declaration would satisfy the lookup.
            format!("unknown {kind} {name}"),
        ))
    }
}
