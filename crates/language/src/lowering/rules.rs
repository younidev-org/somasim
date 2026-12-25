//! Flatten authored definitions, type-check state and rules, and resolve runtime slots.
//!
//! Inheritance establishes the concrete state and rule order before code generation.
//! The native and authored tables retain the same slots, so scheduling can layer
//! transactional actions over fixed mechanisms without translating identities.

use super::{
    DeclarationSpans,
    cells::cell,
    expression::{self, Parameters, Scope},
    name, named,
    section::{Section, at, keyword, unsupported, value},
    unique,
};
use crate::{
    Diagnostic,
    ast::{Body, Node},
    quantity::Unit,
    syntax::{symbol, word},
};
use somasim_model::{
    CellType, Field,
    rules::{
        Action, AgentKind, AgentType, BinaryOp, Dimension, DivisionTransition, Expr, FieldHazard,
        InteractionModulation, Lifecycle, Rule, RuleInteraction, RuleProgram, StateSlot, Statement,
        UnaryOp, Value, ValueType,
    },
};
use std::{collections::BTreeSet, ops::Range};

/// Read type identity and the optional parent before resolving either. All headers are collected
/// first to allow forward inheritance.
///
/// # Parameters
/// - `node`: Agent or cell declaration header.
///
/// # Returns
/// Name, optional parent name, and declared kind.
///
/// # Errors
/// Reports invalid identifiers or a malformed inheritance clause.
pub(super) fn header(node: &Node) -> Result<(&str, Option<&str>, AgentKind), Diagnostic> {
    match node.head.split_whitespace().collect::<Vec<_>>().as_slice() {
        [kind, id] | [kind, id, word::EXTENDS, _] => {
            let kind = if *kind == word::CELL {
                AgentKind::Cell
            } else {
                AgentKind::Agent
            };
            let parent = node
                .head
                .split_whitespace()
                .nth(3)
                .map(|parent| name(node, parent))
                .transpose()?;
            Ok((name(node, id)?, parent, kind))
        }
        _ => Err(at(
            node,
            "INVALID_TYPE_HEADER",
            "expected a type name followed by optional EXTENDS parent",
        )),
    }
}

/// Source identity and direct parent slot before inheritance is flattened.
struct Declaration<'a> {
    /// Original header and body used by diagnostics and override resolution.
    node: &'a Node,
    /// Validated source name borrowed from the header.
    id: &'a str,
    /// Direct ancestor in compiler slot order, if one was declared.
    parent: Option<usize>,
    /// Whether this definition can supply native cell mechanisms.
    kind: AgentKind,
    /// Whether creation and founder placement are prohibited.
    is_abstract: bool,
}

/// Inherited values and source properties before native compilation.
#[derive(Clone)]
struct Definition {
    /// Concrete authored state and compiled rules in stable slot order.
    agent: AgentType,
    /// Inherited native properties awaiting validation and lowering.
    native: Vec<Node>,
}

/// Shared namespaces and source declarations used by every concrete type.
struct Compiler<'a> {
    /// Source definitions in the order used for runtime type slots.
    declarations: Vec<Declaration<'a>>,
    /// Type names with the same indices as the declaration vector.
    names: Vec<&'a str>,
    fields: &'a [Field],
    parameters: &'a Parameters,
    type_spans: &'a DeclarationSpans,
}

impl<'a> Compiler<'a> {
    /// Flatten one agent definition into the ordered compiler table. Resolve the parent first so slot
    /// and rule indices survive overrides.
    ///
    /// # Parameters
    /// - `self`: Compiler with all headers and immutable external namespaces.
    /// - `slot`: Type index being resolved.
    /// - `resolved`: Cache of previously flattened definitions.
    /// - `pending`: Slots on the current ancestor path.
    ///
    /// # Returns
    /// Success when the concrete layout is cached at its original slot.
    ///
    /// # Errors
    /// Reports inheritance cycles or depth, invalid overrides, or invalid state or rule declarations.
    fn resolve(
        &self,
        slot: usize,
        resolved: &mut [Option<Definition>],
        pending: &mut BTreeSet<usize>,
    ) -> Result<(), Diagnostic> {
        if resolved[slot].is_some() {
            return Ok(());
        }
        let source = &self.declarations[slot];
        // Diagnose a cycle before checking the depth of an acyclic path.
        if pending.contains(&slot) {
            return Err(at(
                source.node,
                "INHERITANCE_CYCLE",
                format!("inheritance cycle includes {}", source.id),
            ));
        }
        // Cap unresolved parent frames before recursively flattening an ancestor.
        if pending.len() >= super::MAX_PENDING_DECLARATIONS {
            return Err(at(
                source.node,
                "INHERITANCE_DEPTH",
                format!(
                    "more than {} agent types need resolution at once",
                    super::MAX_PENDING_DECLARATIONS
                ),
            ));
        }
        // A descendant can now distinguish this active frame from a cached ancestor.
        pending.insert(slot);
        // Copy the flattened ancestor before applying any child override.
        let mut definition = if let Some(parent) = source.parent {
            self.resolve(parent, resolved, pending)?;
            resolved[parent].clone().unwrap()
        } else {
            Definition {
                agent: AgentType {
                    id: String::new(),
                    parent: None,
                    kind: source.kind,
                    is_abstract: false,
                    state: Vec::new(),
                    rules: Vec::new(),
                    field_hazards: Vec::new(),
                    division_transition: None,
                    interaction: None,
                },
                native: Vec::new(),
            }
        };
        let agent = &mut definition.agent;
        agent.id = source.id.into();
        agent.parent = source.parent;
        agent.kind = source.kind;
        agent.is_abstract = source.is_abstract;

        let items = Section::body(source.node)?;
        let mut native_seen = DeclarationSpans::new();
        let mut state_seen = DeclarationSpans::new();
        for item in items {
            match keyword(item) {
                word::ABSTRACT | word::RULE | word::OVERRIDE => {}
                word::STATE if item.head == word::STATE => {
                    unique(item, &mut native_seen, word::STATE)?;
                    for binding in Section::body(item)? {
                        let id = name(binding, &binding.head)?;
                        unique(binding, &mut state_seen, id)?;
                        let initial = expression::initializer(binding, self.parameters)?;
                        if initial.ty == ValueType::Scalar(Dimension::AMOUNT)
                            && matches!(initial.value, Value::Scalar(number) if number < 0.0)
                        {
                            return Err(at(
                                binding,
                                "INVALID_AMOUNT",
                                "an amount-valued state initializer must be nonnegative",
                            ));
                        }
                        let state = StateSlot {
                            name: id.into(),
                            value_type: initial.ty,
                            initial: initial.value,
                        };
                        if let Some(inherited) =
                            agent.state.iter_mut().find(|state| state.name == id)
                        {
                            if state.value_type != inherited.value_type {
                                return Err(at(
                                    binding,
                                    "TYPE_MISMATCH",
                                    format!("state override {id} changes the inherited type"),
                                ));
                            }
                            *inherited = state;
                        } else {
                            agent.state.push(state);
                        }
                    }
                }
                _ => {
                    let key = native_key(item)?;
                    unique(item, &mut native_seen, &key)?;
                    if source.kind == AgentKind::Agent
                        && !matches!(key.as_str(), word::DIAMETER | word::MOVEMENT_PER_STEP)
                    {
                        return Err(unsupported(item));
                    }
                    if let Some(inherited) = definition
                        .native
                        .iter_mut()
                        .find(|node| native_key(node).is_ok_and(|name| name == key))
                    {
                        *inherited = item.clone();
                    } else {
                        definition.native.push(item.clone());
                    }
                }
            }
        }
        // Compile rules only after new state slots and overrides have established the actor layout.
        let mut rule_seen = DeclarationSpans::new();
        for item in items
            .iter()
            .filter(|node| matches!(keyword(node), word::RULE | word::OVERRIDE))
        {
            let (id, replace) = rule_header(item)?;
            unique(item, &mut rule_seen, id)?;
            let inherited = agent.rules.iter().position(|rule| rule.name == id);
            if inherited.is_some() != replace {
                let message = if replace {
                    format!("rule {id} has no inherited definition to override")
                } else {
                    format!(
                        "use {} {} {id} to replace the inherited rule",
                        word::OVERRIDE,
                        word::RULE
                    )
                };
                return Err(at(item, "RULE_OVERRIDE", message));
            }
            let context = Scope {
                states: &agent.state,
                locals: &[],
                types: &self.names,
                fields: self.fields,
                controls: &self.parameters.controls,
            };
            let rule = lower_rule(item, id, &context, &self.declarations, self.parameters)?;
            if let Some(index) = inherited {
                agent.rules[index] = rule;
            } else {
                agent.rules.push(rule);
            }
        }
        resolved[slot] = Some(definition);
        pending.remove(&slot);
        Ok(())
    }

    /// Compile fixed mechanisms alongside authored behavior. Use the same inherited source properties
    /// that supplied the concrete state's defaults.
    ///
    /// # Parameters
    /// - `self`: Compiler carrying source and external namespaces.
    /// - `slot`: Type being lowered.
    /// - `definition`: Flattened type whose authored mechanisms will be populated.
    ///
    /// # Returns
    /// The native mechanism table entry for this exact type slot.
    ///
    /// # Errors
    /// Reports invalid fixed properties, dimensions, targets, or extended mechanisms.
    fn native(&self, slot: usize, definition: &mut Definition) -> Result<CellType, Diagnostic> {
        let source = &self.declarations[slot];
        let mut native_nodes = Vec::new();
        let agent = &mut definition.agent;
        for item in &definition.native {
            match keyword(item) {
                word::FIELD_HAZARD => {
                    let field = field_slot(item, named(item)?, self.fields)?;
                    let scope = Section::checked(self.parameters, item, &[word::SENSITIVITY], &[])?;
                    let sensitivity = scope.required(word::SENSITIVITY, |node| {
                        let (text, span) = value(node)?;
                        expression::scalar(
                            text,
                            span,
                            Dimension::FIELD_SENSITIVITY,
                            self.parameters,
                        )
                    })?;
                    agent.field_hazards.push(FieldHazard { field, sensitivity });
                }
                word::DIVISION_TRANSITION if item.head == word::DIVISION_TRANSITION => {
                    let scope = Section::checked(
                        self.parameters,
                        item,
                        &[word::DAUGHTER_TYPE, word::PROBABILITY],
                        &[],
                    )?;
                    let target = scope.required(word::DAUGHTER_TYPE, Ok)?;
                    let daughter_type = type_slot(target, value(target)?.0, &self.declarations)?;
                    if self.declarations[daughter_type].kind != AgentKind::Cell {
                        return Err(at(
                            target,
                            "TYPE_MISMATCH",
                            "a division transition must produce a CELL",
                        ));
                    }
                    agent.division_transition = Some(DivisionTransition {
                        daughter_type,
                        probability: scope.number(word::PROBABILITY, Unit::Scalar)?,
                    });
                }
                word::INTERACTION if item.head == word::INTERACTION => {
                    let extended = Section::body(item)?.iter().any(|item| {
                        matches!(keyword(item), word::TARGET_TYPES | word::MODULATED_BY)
                    });
                    if extended {
                        agent.interaction = Some(self.interaction(item)?);
                    } else {
                        native_nodes.push(item.clone());
                    }
                }
                _ => native_nodes.push(item.clone()),
            }
        }
        if agent.is_abstract && !native_nodes.iter().any(|item| item.head == word::DIAMETER) {
            // The legacy type table still requires a size. Abstract slots never seed.
            let default = format!(
                "1 {}{}",
                crate::syntax::unit::MICRO_PREFIX,
                crate::syntax::unit::METER
            );
            native_nodes.push(Node {
                span: source.node.span.clone(),
                head: word::DIAMETER.into(),
                body: Body::Value(default, source.node.span.clone()),
            });
        }
        let node = Node {
            span: source.node.span.clone(),
            head: source.node.head.clone(),
            body: Body::Block(native_nodes),
        };
        cell(
            &node,
            source.id,
            self.fields,
            self.type_spans,
            self.parameters,
        )
    }

    /// Resolve the authored contact rule and optional field modulation before scheduling. Keep
    /// probabilities and units available for later numerical validation.
    ///
    /// # Parameters
    /// - `self`: Compiler with ordered type and field namespaces.
    /// - `node`: Contact rule block.
    ///
    /// # Returns
    /// A typed contact rule with resolved targets and field slots.
    ///
    /// # Errors
    /// Reports invalid shape, fields, target types, or units.
    fn interaction(&self, node: &Node) -> Result<RuleInteraction, Diagnostic> {
        let scope = Section::checked(
            self.parameters,
            node,
            &[
                word::TARGET_TYPE,
                word::TARGET_TYPES,
                word::RADIUS,
                word::KILL_PROBABILITY,
            ],
            &[word::MODULATED_BY],
        )?;
        let target_types = match (
            scope.find(word::TARGET_TYPE),
            scope.find(word::TARGET_TYPES),
        ) {
            (Some(item), None) => vec![lookup(
                item,
                value(item)?.0,
                self.names.iter().copied(),
                "agent type",
            )?],
            (None, Some(item)) => {
                let (text, _) = value(item)?;
                let names = text
                    .strip_prefix(symbol::OPEN_BRACKET)
                    .and_then(|text| text.strip_suffix(symbol::CLOSE_BRACKET))
                    .ok_or_else(|| at(item, "INVALID_EXPRESSION", "expected a type list"))?;
                let mut result = Vec::new();
                for id in names.split(symbol::COMMA).map(str::trim) {
                    let slot = lookup(item, id, self.names.iter().copied(), "agent type")?;
                    if result.contains(&slot) {
                        return Err(at(
                            item,
                            "DUPLICATE_REFERENCE",
                            format!("duplicate target type {id}"),
                        ));
                    }
                    result.push(slot);
                }
                result
            }
            _ => {
                return Err(at(
                    node,
                    "TARGET_TYPES",
                    format!(
                        "specify exactly one of {} and {}",
                        word::TARGET_TYPE,
                        word::TARGET_TYPES
                    ),
                ));
            }
        };
        let mut modulation = None;
        for item in scope
            .items
            .iter()
            .filter(|item| keyword(item) == word::MODULATED_BY)
        {
            if modulation.is_some() {
                return Err(at(
                    item,
                    "DUPLICATE_DECLARATION",
                    "only one interaction modulator is allowed",
                ));
            }
            let field = field_slot(item, named(item)?, self.fields)?;
            let settings = Section::checked(
                self.parameters,
                item,
                &[word::GAIN, word::MAX_MULTIPLIER],
                &[],
            )?;
            let gain = settings.required(word::GAIN, |node| {
                let (text, span) = value(node)?;
                expression::scalar(
                    text,
                    span,
                    Dimension::INVERSE_CONCENTRATION,
                    self.parameters,
                )
            })?;
            modulation = Some(InteractionModulation {
                field,
                gain,
                max_multiplier: settings.number(word::MAX_MULTIPLIER, Unit::Scalar)?,
            });
        }
        Ok(RuleInteraction {
            target_types,
            radius_um: scope.number(word::RADIUS, Unit::Length)?,
            kill_probability: scope.number(word::KILL_PROBABILITY, Unit::Scalar)?,
            modulation,
        })
    }
}

/// Produce the two behavior tables with identical type slots. Keep models that need only fixed
/// mechanisms on the fixed execution path.
///
/// # Parameters
/// - `nodes`: Top-level AST nodes in source declaration order.
/// - `fields`: Scalar grids visible to mechanisms and expressions.
/// - `parameters`: Resolved constants available during lowering.
/// - `type_spans`: First declarations used for source diagnostics.
/// - `needs_predicates`: Whether measurements need authored actor state and expression evaluation.
///
/// # Returns
/// Native cell definitions and the optional authored rule program.
///
/// # Errors
/// Reports invalid type headers, inheritance, state, rule bodies, or fixed mechanism configuration.
pub(super) fn lower(
    nodes: &[Node],
    fields: &[Field],
    parameters: &Parameters,
    type_spans: &DeclarationSpans,
    needs_predicates: bool,
) -> Result<(Vec<CellType>, RuleProgram), Diagnostic> {
    let nodes: Vec<_> = nodes
        .iter()
        .filter(|node| matches!(keyword(node), word::AGENT | word::CELL))
        .collect();
    let headers = nodes
        .iter()
        .map(|node| header(node))
        .collect::<Result<Vec<_>, _>>()?;
    let names: Vec<_> = headers.iter().map(|(id, _, _)| *id).collect();
    let mut declarations = Vec::new();
    let mut authored = needs_predicates;
    for (node, (id, parent, kind)) in nodes.into_iter().zip(headers.iter().copied()) {
        let parent = parent
            .map(|id| lookup(node, id, names.iter().copied(), "parent type"))
            .transpose()?;
        if kind == AgentKind::Agent
            && parent.is_some_and(|index| headers[index].2 == AgentKind::Cell)
        {
            return Err(at(
                node,
                "INCOMPATIBLE_PARENT",
                "an AGENT cannot inherit CELL mechanisms",
            ));
        }
        let mut is_abstract = false;
        let mut abstract_seen = DeclarationSpans::new();
        for item in Section::body(node)? {
            match keyword(item) {
                word::ABSTRACT if item.head == word::ABSTRACT => {
                    unique(item, &mut abstract_seen, word::ABSTRACT)?;
                    match expression::initializer(item, parameters)?.value {
                        Value::Bool(value) => is_abstract = value,
                        _ => return Err(at(item, "TYPE_MISMATCH", "Abstract requires a Boolean")),
                    }
                    authored = true;
                }
                word::STATE
                | word::RULE
                | word::OVERRIDE
                | word::FIELD_HAZARD
                | word::DIVISION_TRANSITION => authored = true,
                word::INTERACTION => {
                    authored |= Section::body(item)?.iter().any(|item| {
                        matches!(keyword(item), word::TARGET_TYPES | word::MODULATED_BY)
                    });
                }
                _ => {}
            }
        }
        authored |= kind == AgentKind::Agent || parent.is_some();
        declarations.push(Declaration {
            node,
            id,
            parent,
            kind,
            is_abstract,
        });
    }
    // Keep the native-only scheduler available for programs without authored features.
    if !authored {
        let types = declarations
            .iter()
            .map(|d| cell(d.node, d.id, fields, type_spans, parameters))
            .collect::<Result<_, _>>()?;
        return Ok((types, RuleProgram::default()));
    }
    let compiler = Compiler {
        declarations,
        names,
        fields,
        parameters,
        type_spans,
    };
    let mut resolved = vec![None; compiler.declarations.len()];
    let mut pending = BTreeSet::new();
    let mut native = Vec::new();
    let mut types = Vec::new();
    for slot in 0..resolved.len() {
        compiler.resolve(slot, &mut resolved, &mut pending)?;
    }
    for (slot, definition) in resolved.into_iter().enumerate() {
        let mut definition = definition.unwrap();
        let ty = compiler.native(slot, &mut definition)?;
        native.push(ty);
        types.push(definition.agent);
    }
    Ok((
        native,
        RuleProgram {
            types,
            ..RuleProgram::default()
        },
    ))
}

/// Compile a completed-state filter with the same observation types as an agent rule. Each possible
/// concrete type gets its own compiled state indices.
///
/// # Parameters
/// - `text`: Authored predicate expression.
/// - `span`: UTF-8 byte range used for diagnostics.
/// - `type_slot`: Concrete layout against which state names are resolved.
/// - `program`: Flattened type definitions.
/// - `fields`: Field slots shared by the runtime.
/// - `params`: Resolved constants visible to the predicate.
///
/// # Returns
/// A Boolean expression over completed world observations.
///
/// # Errors
/// Reports invalid source, unknown references, or a non-Boolean filter.
pub(super) fn predicate(
    text: &str,
    span: Range<usize>,
    type_slot: usize,
    program: &RuleProgram,
    fields: &[Field],
    params: &Parameters,
) -> Result<Expr, Diagnostic> {
    let ids: Vec<_> = program.types.iter().map(|def| def.id.as_str()).collect();
    let scope = Scope {
        states: &program.types[type_slot].state,
        locals: &[],
        types: &ids,
        fields,
        controls: &params.controls,
    };
    Ok(expression::compile(text, span, &scope, params, Some(ValueType::Bool))?.0)
}

/// Identify inherited native properties. Field-local mechanisms include the field name so an override
/// replaces only the intended binding.
///
/// # Parameters
/// - `node`: Native property or mechanism block.
///
/// # Returns
/// Key shared by base and descendant definitions of the same property.
///
/// # Errors
/// Reports a malformed named field mechanism header.
fn native_key(node: &Node) -> Result<String, Diagnostic> {
    match keyword(node) {
        word::FIELD_RULE | word::FIELD_HAZARD => Ok(format!("{} {}", keyword(node), named(node)?)),
        _ => Ok(node.head.clone()),
    }
}

/// Read a rule name and whether its declaration explicitly replaces an inherited rule. The resolver
/// later checks that the relevant slot exists.
///
/// # Parameters
/// - `node`: Rule header including an optional Override keyword.
///
/// # Returns
/// The validated name and whether it requests replacement.
///
/// # Errors
/// Reports invalid header shape or name.
fn rule_header(node: &Node) -> Result<(&str, bool), Diagnostic> {
    match node.head.split_whitespace().collect::<Vec<_>>().as_slice() {
        [word::RULE, id] => Ok((name(node, id)?, false)),
        [word::OVERRIDE, word::RULE, id] => Ok((name(node, id)?, true)),
        _ => Err(at(
            node,
            "INVALID_RULE_HEADER",
            "expected Rule name or Override Rule name",
        )),
    }
}

/// Build a lifecycle filter, ordered observation bindings, and typed statements. A binding can see
/// earlier observations but cannot refer to future bindings.
///
/// # Parameters
/// - `node`: Concrete rule block in a flattened type.
/// - `id`: Validated rule name.
/// - `scope`: Actor's available state, fields, and type namespace.
/// - `declarations`: Type declarations used by create actions.
/// - `params`: Resolved constant namespace.
///
/// # Returns
/// An invocable rule without unresolved names.
///
/// # Errors
/// Reports invalid events, duplicate bindings, empty actions, or ill-typed statements.
fn lower_rule(
    node: &Node,
    id: &str,
    scope: &Scope<'_>,
    declarations: &[Declaration<'_>],
    params: &Parameters,
) -> Result<Rule, Diagnostic> {
    let mut items = Section::body(node)?;
    let mut event = None;
    if let [item] = items
        && keyword(item) == word::ON
    {
        let matched = match item.head.split_whitespace().collect::<Vec<_>>().as_slice() {
            [word::ON, word::CREATION] => Lifecycle::Creation,
            [word::ON, word::DIVISION] => Lifecycle::Division,
            [word::ON, word::RELEASE] => Lifecycle::Release,
            _ => return Err(unsupported(item)),
        };
        event = Some(matched);
        items = Section::body(item)?;
    }
    let mut locals = Vec::new();
    let mut observations = Vec::new();
    if let Some((observe, tail)) = items.split_first()
        && observe.head == word::OBSERVE
    {
        let mut seen = DeclarationSpans::new();
        for binding in Section::body(observe)? {
            let name = name(binding, &binding.head)?;
            unique(binding, &mut seen, name)?;
            let (text, span) = value(binding)?;
            let local_scope = Scope {
                locals: &locals,
                ..*scope
            };
            let (expr, ty) = expression::compile(text, span, &local_scope, params, None)?;
            locals.push((name.into(), ty));
            observations.push(expr);
        }
        items = tail;
    }
    if items.is_empty() {
        return Err(at(
            node,
            "EMPTY_RULE",
            "expected rule actions after observation bindings",
        ));
    }
    let scope = Scope {
        locals: &locals,
        ..*scope
    };
    let functions = RuleBody {
        scope,
        declarations,
        params,
    };
    let statements = functions.statements(items, &BTreeSet::new(), false)?;
    Ok(Rule {
        name: id.into(),
        event,
        observations,
        statements,
    })
}

/// Borrowed actor scope for compiling nested statements and actions.
struct RuleBody<'a> {
    /// Runtime names accepted in rules after observation binding.
    scope: Scope<'a>,
    /// Type definitions used to distinguish creatable and abstract types.
    declarations: &'a [Declaration<'a>],
    /// Parameters embedded as literals when an action refers to them.
    params: &'a Parameters,
}

impl RuleBody<'_> {
    /// Compile a rule operand in its actor's scope and enforce the type required by its use.
    ///
    /// # Parameters
    /// - `self`: Rule body compiler with visible names.
    /// - `node`: Statement supplying the diagnostic span.
    /// - `text`: Operand or guard expression.
    /// - `ty`: Required type of the operand.
    ///
    /// # Returns
    /// The compiled expression ready for runtime observation.
    ///
    /// # Errors
    /// Reports syntax, name, dimension, or type diagnostics.
    fn expr(&self, node: &Node, text: &str, ty: ValueType) -> Result<Expr, Diagnostic> {
        Ok(expression::compile(text, node.span.clone(), &self.scope, self.params, Some(ty))?.0)
    }

    /// Lower ordered actions and guards while tracking which local handles are known to exist.
    /// Stochastic blocks remain distinct atomic groups for the scheduler.
    ///
    /// # Parameters
    /// - `self`: Rule body compiler with current observation slots.
    /// - `items`: Source statements at this nesting level.
    /// - `established`: Local handle slots guaranteed on entry.
    /// - `stochastic`: Whether an enclosing Chance or Rate already controls this group.
    ///
    /// # Returns
    /// Compiled statements in authored order.
    ///
    /// # Errors
    /// Reports invalid guards, nested stochastic groups, and unguarded or ill-typed actions.
    fn statements(
        &self,
        items: &[Node],
        established: &BTreeSet<usize>,
        stochastic: bool,
    ) -> Result<Vec<Statement>, Diagnostic> {
        let mut result = Vec::new();
        for node in items {
            let head = keyword(node);
            let remaining = node.head[head.len()..].trim();
            let statement = match head {
                // A true guard may prove a local target is safe to use within its body.
                word::WHEN => {
                    let condition = self.expr(node, remaining, ValueType::Bool)?;
                    let mut inner = established.clone();
                    inner.append(&mut known_handles(&condition, true));
                    let actions = self.statements(Section::body(node)?, &inner, stochastic)?;
                    Statement::When(condition, actions)
                }
                word::CHANCE | word::RATE => {
                    if stochastic {
                        return Err(at(
                            node,
                            "NESTED_STOCHASTIC",
                            "Chance and Rate groups cannot nest",
                        ));
                    }
                    let is_chance = head == word::CHANCE;
                    let dimension = if is_chance {
                        Dimension::SCALAR
                    } else {
                        Dimension::INVERSE_TIME
                    };
                    let value = self.expr(node, remaining, ValueType::Scalar(dimension))?;
                    let body = self.statements(Section::body(node)?, established, true)?;
                    if is_chance {
                        Statement::Chance(value, body)
                    } else {
                        Statement::Rate(value, body)
                    }
                }
                _ => Statement::Action(self.action(node, head, remaining, established)?),
            };
            result.push(statement);
        }
        Ok(result)
    }

    /// Resolve an individual action without observing or mutating the world. References become typed
    /// slots and target handles must be guarded on the current branch.
    ///
    /// # Parameters
    /// - `self`: Rule body compiler with current namespaces.
    /// - `node`: Whole source action used for diagnostics.
    /// - `head`: Shared action keyword.
    /// - `arguments`: Remaining text after the keyword.
    /// - `established`: Local handle slots proven present.
    ///
    /// # Returns
    /// A typed action proposal with resolved operands and destinations.
    ///
    /// # Errors
    /// Reports invalid clauses, missing names, incompatible units, and unguarded targets.
    fn action(
        &self,
        node: &Node,
        head: &str,
        arguments: &str,
        established: &BTreeSet<usize>,
    ) -> Result<Action, Diagnostic> {
        let amount = |text| self.expr(node, text, ValueType::Scalar(Dimension::AMOUNT));
        let split = |text, marker| {
            split_clause(text, marker)
                .ok_or_else(|| at(node, "INVALID_ACTION", format!("expected {marker}")))
        };
        let target = |id| {
            let slot = lookup(
                node,
                id,
                self.scope.locals.iter().map(|(name, _)| name.as_str()),
                "observation",
            )?;
            if self.scope.locals[slot].1 != ValueType::Agent || !established.contains(&slot) {
                return Err(at(
                    node,
                    "UNGUARDED_TARGET",
                    format!("check that {id} exists before using it as an action target"),
                ));
            }
            Ok(slot)
        };
        let state = |text: &str| {
            let id = text
                .strip_prefix("self.")
                .or_else(|| {
                    text.strip_prefix(word::STATE)
                        .map(str::trim_start)
                        .and_then(|text| text.strip_prefix(symbol::OPEN_PAREN))
                        .and_then(|text| text.strip_suffix(symbol::CLOSE_PAREN))
                })
                .ok_or_else(|| at(node, "INVALID_ACTION", "expected self.name or State(name)"))?
                .trim();
            lookup(
                node,
                id,
                self.scope.states.iter().map(|slot| slot.name.as_str()),
                "state slot",
            )
        };
        let member = node.head.starts_with("self.");
        if head == word::SET || member {
            let (text, span) = value(node)?;
            let slot = state(if member { &node.head } else { arguments })?;
            let (value, _) = expression::compile(
                text,
                span,
                &self.scope,
                self.params,
                Some(self.scope.states[slot].value_type),
            )?;
            return Ok(Action::Set { slot, value });
        }
        if !matches!(node.body, Body::Statement) {
            return Err(unsupported(node));
        }
        Ok(match head {
            word::TAKE => {
                let (requested, to) = split(arguments, word::FROM)?;
                let (field, store) = match split_clause(to, word::INTO) {
                    Some((field, store)) => (field, Some(state(store)?)),
                    None => (to, None),
                };
                if store.is_some_and(|i| {
                    self.scope.states[i].value_type != ValueType::Scalar(Dimension::AMOUNT)
                }) {
                    return Err(at(
                        node,
                        "TYPE_MISMATCH",
                        "Take requires an amount-valued store",
                    ));
                }
                Action::Take {
                    amount: amount(requested)?,
                    field: field_slot(node, field, self.scope.fields)?,
                    store,
                }
            }
            word::RELEASE => {
                if let Some((requested, field)) = split_clause(arguments, word::OF_FIELD) {
                    Action::ReleaseField {
                        amount: amount(requested)?,
                        field: field_slot(node, field, self.scope.fields)?,
                    }
                } else {
                    Action::Release(target(arguments)?)
                }
            }
            word::CAPTURE => Action::Capture(target(arguments)?),
            word::CREATE => {
                let (id, scope) = split(arguments, word::IN)?;
                if scope != word::CONTENTS {
                    return Err(at(node, "INVALID_ACTION", "Create requires In Contents"));
                }
                Action::Create(type_slot(node, id, self.declarations)?)
            }
            word::MOVE => {
                let (distance, direction) = split(arguments, word::ALONG)?;
                Action::Move {
                    distance: self.expr(node, distance, ValueType::Scalar(Dimension::LENGTH))?,
                    direction: self.expr(node, direction, ValueType::Vector)?,
                }
            }
            word::REMOVE => Action::Remove(
                (!arguments.is_empty())
                    .then(|| target(arguments))
                    .transpose()?,
            ),
            word::RUPTURE if arguments.is_empty() => Action::Rupture,
            _ => return Err(unsupported(node)),
        })
    }
}

/// Compute only handle facts guaranteed by the Boolean result. When multiple branches can produce
/// that result, intersect their proofs.
///
/// # Parameters
/// - `expr`: Typed Boolean guard.
/// - `outcome`: Truth value required to enter the branch.
///
/// # Returns
/// Local handle slots known to exist under that outcome.
fn known_handles(expr: &Expr, outcome: bool) -> BTreeSet<usize> {
    match expr {
        Expr::Exists(inner) if outcome => match inner.as_ref() {
            Expr::Local(slot) => BTreeSet::from([*slot]),
            _ => BTreeSet::new(),
        },
        Expr::Unary(UnaryOp::Not, inner) => known_handles(inner, !outcome),
        Expr::Binary(op @ (BinaryOp::And | BinaryOp::Or), left, right) => {
            let mut left = known_handles(left, outcome);
            let mut right = known_handles(right, outcome);
            // Both operands must prove a fact for a disjunctive outcome.
            if (*op == BinaryOp::And) == outcome {
                left.append(&mut right);
                left
            } else {
                left.intersection(&right).copied().collect()
            }
        }
        _ => BTreeSet::new(),
    }
}

/// Split around a whole whitespace-delimited clause marker. This keeps substrings in property or
/// observation names from becoming separators.
///
/// # Parameters
/// - `text`: Action argument text.
/// - `marker`: Complete separator spelling from the syntax table.
///
/// # Returns
/// Trimmed text before and after the first complete marker.
fn split_clause<'a>(text: &'a str, marker: &str) -> Option<(&'a str, &'a str)> {
    for (start, _) in text.match_indices(marker) {
        let (left, right) = (&text[..start], &text[start + marker.len()..]);
        if left.ends_with(char::is_whitespace) && right.starts_with(char::is_whitespace) {
            return Some((left.trim(), right.trim()));
        }
    }
    None
}

/// Resolve an authored identifier in a single ordered namespace. Return the slot consumed by the
/// scheduler or evaluator.
///
/// # Parameters
/// - `node`: Referencing source location.
/// - `id`: Name to resolve.
/// - `names`: Namespace entries in their runtime slot order.
/// - `kind`: Namespace name used in diagnostics.
///
/// # Returns
/// The matching slot index.
///
/// # Errors
/// Reports an unknown reference in that namespace.
fn lookup<'a>(
    node: &Node,
    id: &str,
    mut names: impl Iterator<Item = &'a str>,
    kind: &str,
) -> Result<usize, Diagnostic> {
    names
        .position(|name| name == id)
        .ok_or_else(|| at(node, "UNKNOWN_REFERENCE", format!("unknown {kind} {id:?}")))
}

/// Use the environment's declared grid order to bind a field reference sent to the runtime.
///
/// # Parameters
/// - `node`: Statement referencing the field.
/// - `id`: Authored field name.
/// - `fields`: Environment fields in slot order.
///
/// # Returns
/// Field grid index.
///
/// # Errors
/// Reports an unknown field.
fn field_slot(node: &Node, id: &str, fields: &[Field]) -> Result<usize, Diagnostic> {
    lookup(
        node,
        id,
        fields.iter().map(|field| field.name.as_str()),
        "field",
    )
}

/// Bind a concrete type usable by Create. Abstract definitions can participate in selection and
/// inheritance but cannot become new agents.
///
/// # Parameters
/// - `node`: Source action creating the type.
/// - `id`: Authored agent type name.
/// - `declarations`: Type definitions in compiler slot order.
///
/// # Returns
/// Index of a creatable concrete type.
///
/// # Errors
/// Reports an unknown or abstract type.
fn type_slot(node: &Node, id: &str, declarations: &[Declaration<'_>]) -> Result<usize, Diagnostic> {
    let slot = lookup(node, id, declarations.iter().map(|d| d.id), "agent type")?;
    if declarations[slot].is_abstract {
        return Err(at(
            node,
            "ABSTRACT_TYPE",
            format!("cannot instantiate abstract type {id}"),
        ));
    }
    Ok(slot)
}
