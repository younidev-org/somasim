//! Type-check authored expressions and lower names to immutable model slots.
//!
//! Static expressions fold before world construction. Runtime expressions retain only
//! typed observations and canonical quantities, so actor rules and measurements use
//! the same operator semantics without resolving source names during a time step.

use super::{
    name,
    section::{Section, at, value},
};
use crate::{
    Diagnostic,
    ast::Node,
    quantity::{self, Unit},
    syntax::{symbol, unit, word},
};
use somasim_model::{
    Field,
    rules::{BinaryOp, Dimension, Expr, StateSlot, UnaryOp, Value, ValueType},
};
use std::{
    collections::{BTreeMap, HashMap},
    ops::Range,
};

/// Compile-time constants keyed by the authored names available to an expression.
pub(super) struct Parameters {
    values: HashMap<String, Constant>,
    functions: Functions,
    pub(super) controls: BTreeMap<String, f64>,
}

type Functions = HashMap<String, Function>;
struct Function {
    args: Vec<String>,
    body: String,
    span: Range<usize>,
}

fn functions(nodes: &[Node]) -> Result<Functions, Diagnostic> {
    let mut result = HashMap::new();
    let mut seen = HashMap::new();
    for node in nodes.iter().filter(|n| super::keyword(n) == word::FUNCTION) {
        let invalid = || {
            at(
                node,
                "INVALID_FUNCTION",
                "expected FUNCTION name(x, y): and one return expression",
            )
        };
        let (id, args) = node.head[word::FUNCTION.len()..]
            .trim()
            .strip_suffix(')')
            .and_then(|s| s.split_once('('))
            .ok_or_else(invalid)?;
        let id = name(node, id.trim())?;
        super::unique(node, &mut seen, id)?;
        if id == word::GRADIENT_CALL {
            return Err(invalid());
        }
        let mut arguments = Vec::new();
        let mut used = HashMap::new();
        if !args.trim().is_empty() {
            for arg in args.split(',') {
                let arg = name(node, arg.trim())?;
                super::unique(node, &mut used, arg)?;
                arguments.push(arg.to_owned());
            }
        }
        let [ret] = Section::body(node)? else {
            return Err(invalid());
        };
        if !matches!(ret.body, crate::ast::Body::Statement) || super::keyword(ret) != word::RETURN {
            return Err(invalid());
        }
        let body = ret.head[word::RETURN.len()..].trim();
        if body.is_empty() {
            return Err(invalid());
        }
        result.insert(
            id.to_owned(),
            Function {
                args: arguments,
                body: body.into(),
                span: ret.span.clone(),
            },
        );
    }
    Ok(result)
}

/// Maximum active expression frames, including those held by referenced parameters.
const MAX_EXPRESSION_DEPTH: usize = 128;

/// One folded value paired with its physical dimension or primitive type.
#[derive(Clone, Copy)]
pub(super) struct Constant {
    /// Boolean, vector, or scalar already normalized to its canonical units.
    pub value: Value,
    /// Dimensional metadata retained even when the value is zero.
    pub ty: ValueType,
}

/// The inferred type remains next to the expression until its caller checks it.
#[derive(Clone)]
struct Typed {
    /// Operations with resolved names and canonical scale conversions.
    expr: Expr,
    /// Inferred type used to check operator operands and receiving contexts.
    ty: ValueType,
}

impl Constant {
    /// Embed an already folded constant in a typed expression. This is how parameter references
    /// become independent of source name lookups after lowering.
    ///
    /// # Parameters
    /// - `self`: Constant in the engine's canonical units.
    ///
    /// # Returns
    /// A literal expression with its original type and dimensions.
    fn literal(self) -> Typed {
        Typed {
            expr: Expr::Literal(self.value),
            ty: self.ty,
        }
    }
}

/// Collect the complete parameter namespace before resolving any value. This supports forward
/// references while reporting errors in declaration order.
///
/// # Parameters
/// - `node`: The single parameter block and its ordered bindings.
///
/// # Returns
/// Resolved constants keyed by authored identifiers.
///
/// # Errors
/// Reports malformed bindings, duplicate or missing names, cyclic or over-deep resolution, and
/// invalid constant expressions.
pub(super) fn parameters(node: Option<&Node>, nodes: &[Node]) -> Result<Parameters, Diagnostic> {
    // Collect every name first so references may point at later declarations.
    let functions = functions(nodes)?;
    let bindings = node.map(Section::body).transpose()?.unwrap_or_default();
    let mut declarations = HashMap::new();
    let mut spans = super::DeclarationSpans::new();
    for binding in bindings {
        let id = name(binding, &binding.head)?;
        super::unique(binding, &mut spans, id)?;
        value(binding)?;
        declarations.insert(id, binding);
    }
    // Cache successful results and track only the active dependency path.
    let mut values = enum_values(nodes)?;
    let mut resolving = Vec::new();
    for binding in bindings {
        resolve_parameter(
            &binding.head,
            &declarations,
            &functions,
            &mut values,
            &mut resolving,
            &binding.span,
            0,
        )?;
    }
    let mut params = Parameters {
        values,
        functions,
        controls: BTreeMap::new(),
    };
    if let Some(block) = nodes.iter().find(|node| node.head == word::CONTROLS) {
        let mut seen = super::DeclarationSpans::new();
        for entry in Section::body(super::singleton(nodes, word::CONTROLS, block.span.end)?)? {
            let id = name(entry, &entry.head)?;
            super::unique(entry, &mut seen, id)?;
            let (text, span) = value(entry)?;
            let default = scalar(text, span, Dimension::SCALAR, &params)?;
            params.controls.insert(id.into(), default);
        }
    }
    Ok(params)
}

/// Assign stable ordinals to qualified enum members in declaration order.
fn enum_values(nodes: &[Node]) -> Result<HashMap<String, Constant>, Diagnostic> {
    let mut values = HashMap::new();
    let mut enums = super::DeclarationSpans::new();
    for (index, entry) in nodes
        .iter()
        .filter(|node| super::keyword(node) == word::ENUM)
        .enumerate()
    {
        let id = super::named(entry)?;
        if matches!(id, word::SELF | word::FIELD_ACCESS | word::CONTROL_ACCESS) {
            return Err(at(
                entry,
                "INVALID_NAME",
                format!("{id} is a built-in namespace"),
            ));
        }
        super::unique(entry, &mut enums, id)?;
        let (text, _) = value(entry)?;
        let members = super::compact::list(entry, text)?;
        let ty = ValueType::Enum {
            declaration: index,
            variants: members.len(),
        };
        let mut seen = super::DeclarationSpans::new();
        for (ordinal, member) in members.into_iter().enumerate() {
            super::unique(entry, &mut seen, member)?;
            values.insert(
                format!("{id}.{member}"),
                Constant {
                    value: Value::Scalar(ordinal as f64),
                    ty,
                },
            );
        }
    }
    Ok(values)
}

/// Resolve and cache one parameter on demand. Pending names track the current forward dependency
/// chain for diagnostics.
///
/// # Parameters
/// - `id`: Name to resolve.
/// - `declarations`: All authored parameter bindings.
/// - `values`: Completed values memoized for this model.
/// - `resolving`: Names currently on the resolution stack, outermost first.
/// - `span`: Original byte range of the requesting expression.
/// - `depth`: Expression frames still active in the calling parameter.
///
/// # Returns
/// The value and type of the named parameter.
///
/// # Errors
/// Reports an unknown name, dependency cycle, depth limit, or invalid constant.
fn resolve_parameter(
    id: &str,
    declarations: &HashMap<&str, &Node>,
    functions: &Functions,
    values: &mut HashMap<String, Constant>,
    resolving: &mut Vec<String>,
    span: &Range<usize>,
    depth: usize,
) -> Result<Constant, Diagnostic> {
    // A completed constant needs neither a new parser nor a dependency frame.
    if let Some(resolved) = values.get(id) {
        return Ok(*resolved);
    }
    let binding = declarations.get(id).ok_or_else(|| {
        Diagnostic::new(
            "UNKNOWN_REFERENCE",
            span.clone(),
            format!("unknown parameter {id}"),
        )
    })?;
    if resolving.iter().any(|pending| pending == id) {
        return Err(at(
            binding,
            "PARAMETER_CYCLE",
            format!(
                "parameter {id} depends on itself through {}",
                resolving.join(" -> ")
            ),
        ));
    }
    // A forward reference can start a fresh parser, so expression nesting alone
    // cannot bound the combined call stack.
    if resolving.len() >= super::MAX_PENDING_DECLARATIONS {
        // Point at the declaration that could not be entered.
        return Err(at(
            binding,
            "PARAMETER_DEPTH",
            format!(
                "more than {} parameters need resolution at once",
                super::MAX_PENDING_DECLARATIONS
            ),
        ));
    }
    resolving.push(id.to_owned());
    let (text, value_span) = value(binding)?;
    // Keep active syntax frames in the depth budget across parameter boundaries.
    let result = Parser::new(
        text,
        value_span.clone(),
        None,
        depth,
        functions,
        &mut |id, depth| {
            resolve_parameter(
                id,
                declarations,
                functions,
                values,
                resolving,
                &value_span,
                depth,
            )
        },
    )
    .finish()?;
    let result = constant(result, value_span)?;
    // Commit only after the complete expression has folded to a finite value.
    resolving.pop();
    values.insert(id.to_owned(), result);
    Ok(result)
}

/// Compile a property or state initializer with access to resolved constants only. Initial values
/// cannot observe agents or field grids.
///
/// # Parameters
/// - `node`: Assignment whose value and span supply the expression.
/// - `params`: Resolved constants for this model.
///
/// # Returns
/// A folded and dimensioned initializer.
///
/// # Errors
/// Propagates malformed assignments, unknown names, and invalid constant expressions.
pub(super) fn initializer(node: &Node, params: &Parameters) -> Result<Constant, Diagnostic> {
    let (text, span) = value(node)?;
    static_value(text, span, params)
}

/// Parse and fold text outside a runtime scope. Embed parameter values before evaluating so no model
/// state can enter the calculation.
///
/// # Parameters
/// - `text`: Authored expression spelling.
/// - `span`: Half-open byte range of the expression in source.
/// - `params`: Canonical constants visible to static expressions.
///
/// # Returns
/// The finite value and inferred type.
///
/// # Errors
/// Reports unknown parameters, syntax or type errors, and nonfinite results.
fn static_value(
    text: &str,
    span: Range<usize>,
    params: &Parameters,
) -> Result<Constant, Diagnostic> {
    let mut get = |id: &str, _depth| {
        params.values.get(id).copied().ok_or_else(|| {
            Diagnostic::new(
                "UNKNOWN_REFERENCE",
                span.clone(),
                format!("unknown parameter {id}"),
            )
        })
    };
    constant(
        Parser::new(text, span.clone(), None, 0, &params.functions, &mut get).finish()?,
        span,
    )
}

/// Read a constant of the required physical dimension. Property types use this boundary before
/// numerical validation checks their ranges.
///
/// # Parameters
/// - `text`: Authored quantity expression.
/// - `span`: Original expression range in bytes.
/// - `expected`: Physical dimension required by the property.
/// - `params`: Resolved parameter namespace.
///
/// # Returns
/// The numeric value in canonical units.
///
/// # Errors
/// Reports invalid constant expressions or incompatible type or dimension.
pub(super) fn scalar(
    text: &str,
    span: Range<usize>,
    expected: Dimension,
    params: &Parameters,
) -> Result<f64, Diagnostic> {
    let value = static_value(text, span.clone(), params)?;
    match (value.value, value.ty) {
        (Value::Scalar(number), ValueType::Scalar(dimension)) if dimension == expected => {
            Ok(number)
        }
        _ => Err(Diagnostic::new(
            "INVALID_UNIT",
            span,
            "expression has incompatible units or type",
        )),
    }
}

/// Map literal-property unit categories into the dimension algebra used by expressions. This lets
/// properties accept parameters and inline quantities under one contract.
///
/// # Parameters
/// - `unit`: Literal unit category of the receiving property.
///
/// # Returns
/// Exponents for length, time, amount, and force.
pub(super) fn property_dimension(unit: Unit) -> Dimension {
    match unit {
        Unit::Scalar => Dimension::SCALAR,
        Unit::Length => Dimension::LENGTH,
        Unit::Time => Dimension::TIME,
        Unit::Concentration => Dimension::CONCENTRATION,
        Unit::Diffusivity => Dimension([2, -1, 0, 0]),
        Unit::InverseTime => Dimension::INVERSE_TIME,
        Unit::VolumeRate => Dimension([3, -1, 0, 0]),
        Unit::ConcentrationRate => Dimension([-3, -1, 1, 0]),
        Unit::AmountRate => Dimension([0, -1, 1, 0]),
    }
}

/// Compile a property vector or interval with one shared trailing unit. Components are dimensionless
/// until the suffix scales all of them.
///
/// # Parameters
/// - `text`: Bracketed components and their common suffix.
/// - `span`: Original byte range of the entire property value.
/// - `unit`: Required unit family for the suffix.
/// - `params`: Resolved parameters visible inside components.
///
/// # Returns
/// Exactly N coordinates in canonical units in the authored order.
///
/// # Errors
/// Reports invalid delimiters, component count, incompatible units, or nonfinite values.
pub(super) fn vector<const N: usize>(
    text: &str,
    span: Range<usize>,
    unit: Unit,
    params: &Parameters,
) -> Result<[f64; N], Diagnostic> {
    let invalid = || {
        Diagnostic::new(
            "INVALID_UNIT",
            span.clone(),
            format!("expected {N} components and a compatible unit"),
        )
    };
    let (components, suffix) = text
        .strip_prefix(symbol::OPEN_BRACKET)
        .and_then(|text| text.rsplit_once(symbol::CLOSE_BRACKET))
        .ok_or_else(invalid)?;
    let scale = unit.scale(suffix.trim()).ok_or_else(invalid)?;
    let mut start = 0;
    let mut depth = 0i32;
    let mut result = Vec::with_capacity(N);
    for (index, ch) in components
        .char_indices()
        .chain([(components.len(), symbol::COMMA)])
    {
        match ch {
            symbol::OPEN_PAREN | symbol::OPEN_BRACKET => depth += 1,
            symbol::CLOSE_PAREN | symbol::CLOSE_BRACKET => depth -= 1,
            symbol::COMMA if depth == 0 => {
                let number = scalar(
                    &components[start..index],
                    span.clone(),
                    Dimension::SCALAR,
                    params,
                )?;
                let scaled = number * scale;
                if !scaled.is_finite() {
                    return Err(invalid());
                }
                result.push(scaled);
                start = index + 1;
            }
            _ => {}
        }
    }
    result.try_into().map_err(|_| invalid())
}

/// Names shared by an agent's rule or a completed-state measurement filter.
pub(super) struct Scope<'a> {
    /// State layout of the concrete actor, in compiled order.
    pub states: &'a [StateSlot],
    /// Earlier observation names and types in their evaluation order.
    pub locals: &'a [(String, ValueType)],
    /// Agent type names in shared program order.
    pub types: &'a [&'a str],
    /// Environment fields in native lattice-slot order.
    pub fields: &'a [Field],
    /// Immutable run controls available to runtime expressions.
    pub controls: &'a BTreeMap<String, f64>,
}

/// Lower a runtime expression to immutable observation slots. If the caller supplies a type, enforce
/// the contract of its guard, action, or binding.
///
/// # Parameters
/// - `text`: Authored expression text.
/// - `span`: Original UTF-8 byte range available for diagnostics.
/// - `scope`: States, observations, types, and grids available to the actor.
/// - `params`: Constants eligible for literal substitution.
/// - `expected`: Optional type required by the caller.
///
/// # Returns
/// The compiled expression and its inferred type.
///
/// # Errors
/// Reports source syntax, lookup, unit, or expected-type diagnostics.
pub(super) fn compile(
    text: &str,
    span: Range<usize>,
    scope: &Scope<'_>,
    params: &Parameters,
    expected: Option<ValueType>,
) -> Result<(Expr, ValueType), Diagnostic> {
    let mut get = |id: &str, _depth| {
        params.values.get(id).copied().ok_or_else(|| {
            Diagnostic::new(
                "UNKNOWN_REFERENCE",
                span.clone(),
                format!("unknown parameter or observation {id}"),
            )
        })
    };
    let typed = Parser::new(
        text,
        span.clone(),
        Some(scope),
        0,
        &params.functions,
        &mut get,
    )
    .finish()?;
    // Compare against a caller-supplied type only when it requests one.
    if let Some(expected) = expected
        && typed.ty != expected
    {
        // Keep the authored extent so an editor can mark the incompatible expression.
        return Err(Diagnostic::new(
            "TYPE_MISMATCH",
            span,
            format!("expected {expected:?}, got {:?}", typed.ty),
        ));
    }
    Ok((typed.expr, typed.ty))
}

/// Pratt parser whose borrowed suffix shrinks as tokens are consumed.
struct Parser<'a, 's, 'p, F> {
    /// Remaining UTF-8 expression suffix.
    rest: &'a str,
    /// Authored range reported even when logical text was layout-normalized.
    span: Range<usize>,
    /// Observation namespace present only in runtime expressions.
    scope: Option<&'s Scope<'s>>,
    /// Resolves constants on demand during a forward-reference pass.
    parameter: &'p mut F,
    functions: &'s Functions,
    bindings: HashMap<&'s str, Typed>,
    calls: Vec<&'s str>,
    remaining: usize,
    /// Active syntax frames shared across any nested parameter parses.
    depth: usize,
}

impl<'a, 's, 'p, F> Parser<'a, 's, 'p, F>
where
    F: FnMut(&str, usize) -> Result<Constant, Diagnostic>,
{
    /// Start a parser for one complete expression with an explicit evaluation context. Static and
    /// dynamic callers share syntax and differ in the names they can resolve.
    ///
    /// # Parameters
    /// - `rest`: Unconsumed expression text.
    /// - `span`: Original byte range used for diagnostics.
    /// - `scope`: Runtime names, when evaluation may observe the world.
    /// - `depth`: Already active expression frames, including calling parameters.
    /// - `parameter`: Resolver for constant names found while consuming tokens.
    ///
    /// # Returns
    /// A cursor at the start of the expression with the inherited depth budget.
    fn new(
        rest: &'a str,
        span: Range<usize>,
        scope: Option<&'s Scope<'s>>,
        depth: usize,
        functions: &'s Functions,
        parameter: &'p mut F,
    ) -> Self {
        Self {
            rest,
            span,
            scope,
            parameter,
            functions,
            bindings: HashMap::new(),
            calls: Vec::new(),
            remaining: 16384,
            depth,
        }
    }

    /// Attach a parser failure to the expression's authored range. The caller owns the range because
    /// logical text may have been normalized across physical lines.
    ///
    /// # Parameters
    /// - `self`: Parser holding the current source range.
    /// - `code`: Stable machine-readable diagnostic code.
    /// - `message`: Human-readable cause or expected form.
    ///
    /// # Returns
    /// A diagnostic suitable for the CLI or editor.
    fn error(&self, code: &'static str, message: impl Into<String>) -> Diagnostic {
        Diagnostic::new(code, self.span.clone(), message)
    }

    /// Parse one expression and require full consumption. This prevents a valid prefix from masking a
    /// mistyped suffix.
    ///
    /// # Parameters
    /// - `self`: Parser with the complete expression still unread.
    ///
    /// # Returns
    /// A typed tree covering the complete expression.
    ///
    /// # Errors
    /// Reports expression failures or unexpected trailing input.
    fn finish(&mut self) -> Result<Typed, Diagnostic> {
        let expr = self.expression(0)?;
        if !self.rest.trim().is_empty() {
            return Err(self.error(
                "INVALID_EXPRESSION",
                format!("unexpected expression text {:?}", self.rest.trim()),
            ));
        }
        Ok(expr)
    }

    // Both numbers and clauses use complete source tokens. Compounds must be
    // checked before their single-character prefixes in the operator table.
    /// Consume an operator or keyword without matching a prefix of a longer identifier. Call it with
    /// complete spellings from the shared syntax table.
    ///
    /// # Parameters
    /// - `self`: Cursor that advances on a match.
    /// - `token`: Nonempty keyword or compound operator.
    ///
    /// # Returns
    /// Whether the whole token matched and was consumed.
    fn token(&mut self, token: &str) -> bool {
        let rest = self.rest.trim_start();
        let Some(suffix) = rest.strip_prefix(token) else {
            return false;
        };
        if token.as_bytes()[0].is_ascii_alphabetic()
            && suffix.chars().next().is_some_and(identifier_char)
        {
            return false;
        }
        self.rest = suffix;
        true
    }

    /// Consume a single punctuation operator after optional spacing. Callers test compound operators
    /// first when their prefixes overlap.
    ///
    /// # Parameters
    /// - `self`: Cursor that advances on a match.
    /// - `token`: Shared punctuation character to recognize.
    ///
    /// # Returns
    /// Whether the character was consumed.
    fn punct(&mut self, token: char) -> bool {
        let rest = self.rest.trim_start();
        if let Some(suffix) = rest.strip_prefix(token) {
            self.rest = suffix;
            return true;
        }
        false
    }

    /// Require punctuation at a mandatory grammatical boundary. Keep the delimiter check beside the
    /// production that depends on it.
    ///
    /// # Parameters
    /// - `self`: Cursor positioned after the preceding expression text.
    /// - `token`: Required punctuation character.
    ///
    /// # Returns
    /// Success after consuming the delimiter.
    ///
    /// # Errors
    /// Reports the required punctuation when it is absent.
    fn require(&mut self, token: char) -> Result<(), Diagnostic> {
        self.punct(token)
            .then_some(())
            .ok_or_else(|| self.error("INVALID_EXPRESSION", format!("expected {token:?}")))
    }

    /// Read one expression name. Retain dashes within identifiers, so binary subtraction needs a
    /// separate operator token.
    ///
    /// # Parameters
    /// - `self`: Cursor positioned before a name or operand.
    ///
    /// # Returns
    /// The name slice borrowed from expression text.
    ///
    /// # Errors
    /// Reports a missing or invalid leading name character.
    fn identifier(&mut self) -> Result<&'a str, Diagnostic> {
        let rest = self.rest.trim_start();
        let end = rest.find(|ch| !identifier_char(ch)).unwrap_or(rest.len());
        let id = &rest[..end];
        if id
            .as_bytes()
            .first()
            .is_none_or(|byte| !byte.is_ascii_alphabetic())
        {
            return Err(self.error(
                "INVALID_EXPRESSION",
                format!("expected a name or value near {rest:?}"),
            ));
        }
        self.rest = &rest[end..];
        Ok(id)
    }

    /// Parse one precedence level and type-check as operators attach. The depth and operator limits
    /// keep incomplete or oversized editor input bounded.
    ///
    /// # Parameters
    /// - `self`: Cursor carrying the current nesting depth.
    /// - `minimum`: Lowest binding power admitted by this invocation.
    ///
    /// # Returns
    /// A typed precedence subtree ending before the next weaker operator.
    ///
    /// # Errors
    /// Reports syntax, type, depth, or chained-comparison failures.
    fn expression(&mut self, minimum: u8) -> Result<Typed, Diagnostic> {
        if self.depth >= MAX_EXPRESSION_DEPTH {
            return Err(self.error(
                "INVALID_EXPRESSION",
                format!("expression nesting exceeds {MAX_EXPRESSION_DEPTH}"),
            ));
        }
        self.depth += 1;
        let mut lhs = if self.token(word::NOT) {
            let operand = self.expression(3)?;
            self.require_type(&operand, ValueType::Bool)?;
            Typed {
                expr: Expr::Unary(UnaryOp::Not, Box::new(operand.expr)),
                ty: operand.ty,
            }
        } else if self.punct(symbol::MINUS) {
            let operand = self.expression(7)?;
            self.numeric(&operand)?;
            Typed {
                expr: Expr::Unary(UnaryOp::Negate, Box::new(operand.expr)),
                ty: operand.ty,
            }
        } else if self.punct(symbol::PLUS) {
            let operand = self.expression(7)?;
            self.numeric(&operand)?;
            operand
        } else {
            self.primary()?
        };
        // A comparison produces a Boolean, so this precedence level admits only one.
        let mut compared = false;
        let mut operators = 0;
        loop {
            if minimum <= 4 && !compared && self.token(word::EXISTS) {
                self.require_type(&lhs, ValueType::Agent)?;
                lhs = Typed {
                    expr: Expr::Exists(Box::new(lhs.expr)),
                    ty: ValueType::Bool,
                };
                compared = true;
                continue;
            }
            let Some((power, op)) = self.operator(minimum) else {
                break;
            };
            if power == 4 && compared {
                return Err(self.error("INVALID_EXPRESSION", "comparisons cannot be chained"));
            }
            compared |= power == 4;
            operators += 1;
            if operators >= 128 {
                return Err(self.error(
                    "INVALID_EXPRESSION",
                    "expression contains too many operators",
                ));
            }
            let rhs = self.expression(power + 1)?;
            lhs = self.binary(op, lhs, rhs)?;
        }
        self.depth -= 1;
        Ok(lhs)
    }

    /// Match a binary operator at the current precedence floor. Compound operators are checked before
    /// single-character prefixes.
    ///
    /// # Parameters
    /// - `self`: Cursor to advance only when an eligible operator matches.
    /// - `minimum`: Lowest binding power permitted by the caller.
    ///
    /// # Returns
    /// The binding power and operation, when recognized.
    fn operator(&mut self, minimum: u8) -> Option<(u8, BinaryOp)> {
        use BinaryOp::*;
        let words = [
            (word::OR, 1, Or),
            (word::AND, 2, And),
            (symbol::EQUAL, 4, Equal),
            (symbol::NOT_EQUAL, 4, NotEqual),
            (symbol::LESS_OR_EQUAL, 4, LessEqual),
            (symbol::GREATER_OR_EQUAL, 4, GreaterEqual),
        ];
        for (token, power, op) in words {
            if power >= minimum && self.token(token) {
                return Some((power, op));
            }
        }
        let chars = [
            (symbol::LESS, 4, Less),
            (symbol::GREATER, 4, Greater),
            (symbol::PLUS, 5, Add),
            (symbol::MINUS, 5, Subtract),
            (symbol::MULTIPLY, 6, Multiply),
            (symbol::SLASH, 6, Divide),
        ];
        for (token, power, op) in chars {
            if power >= minimum && self.punct(token) {
                return Some((power, op));
            }
        }
        None
    }

    /// Confirm that a compiled expression supplies the type required by its context. Exact
    /// dimensional agreement avoids implicit unit coercions.
    ///
    /// # Parameters
    /// - `self`: Parser carrying the expression location.
    /// - `value`: Already inferred expression.
    /// - `expected`: Required scalar dimension, vector, Boolean, or handle type.
    ///
    /// # Returns
    /// Success when the types agree.
    ///
    /// # Errors
    /// Reports the expected and actual type.
    fn require_type(&self, value: &Typed, expected: ValueType) -> Result<(), Diagnostic> {
        if value.ty == expected {
            return Ok(());
        }
        Err(self.error(
            "TYPE_MISMATCH",
            format!("expected {expected:?}, got {:?}", value.ty),
        ))
    }

    /// Extract dimensions for an arithmetic operand. Logical values and agent handles cannot be
    /// promoted to numbers.
    ///
    /// # Parameters
    /// - `self`: Parser carrying the diagnostic range.
    /// - `value`: Already inferred operand.
    ///
    /// # Returns
    /// The physical dimension of the scalar operand.
    ///
    /// # Errors
    /// Reports a type mismatch for a nonscalar operand.
    fn numeric(&self, value: &Typed) -> Result<Dimension, Diagnostic> {
        match value.ty {
            ValueType::Scalar(dimension) => Ok(dimension),
            _ => Err(self.error("TYPE_MISMATCH", "expected a numeric quantity")),
        }
    }

    /// Apply the type and unit rules for a binary node. Insert a scale factor for products and ratios
    /// when the canonical basis of the result differs from the operands.
    ///
    /// # Parameters
    /// - `self`: Parser carrying the diagnostic range.
    /// - `op`: Operation selected by precedence parsing.
    /// - `lhs`: Typed left operand.
    /// - `rhs`: Typed right operand.
    ///
    /// # Returns
    /// A typed binary expression in canonical units.
    ///
    /// # Errors
    /// Reports incompatible operands, dimension overflow, or nonrepresentable scale conversion.
    fn binary(&self, op: BinaryOp, lhs: Typed, rhs: Typed) -> Result<Typed, Diagnostic> {
        use BinaryOp::*;
        let mut conversion = 1.0;
        let ty = match op {
            And | Or => {
                self.require_type(&lhs, ValueType::Bool)?;
                self.require_type(&rhs, ValueType::Bool)?;
                ValueType::Bool
            }
            Equal | NotEqual if matches!(lhs.ty, ValueType::Bool | ValueType::Enum { .. }) => {
                self.require_type(&rhs, lhs.ty)?;
                ValueType::Bool
            }
            Add | Subtract | Min | Equal | NotEqual | Less | LessEqual | Greater | GreaterEqual => {
                self.numeric(&lhs)?;
                self.require_type(&rhs, lhs.ty)?;
                match op {
                    Add | Subtract | Min => lhs.ty,
                    _ => ValueType::Bool,
                }
            }
            Multiply | Divide => {
                let left = self.numeric(&lhs)?;
                let right = self.numeric(&rhs)?;
                let dimension = combine(left, right, op == Divide).ok_or_else(|| {
                    self.error(
                        "INVALID_UNIT",
                        "quantity dimension exceeds the supported range",
                    )
                })?;
                // Convert through a coherent basis before expressing the result canonically.
                conversion = if op == Divide {
                    canonical_scale(left) / canonical_scale(right) / canonical_scale(dimension)
                } else {
                    canonical_scale(left) * canonical_scale(right) / canonical_scale(dimension)
                };
                if !conversion.is_finite() || conversion == 0.0 {
                    return Err(self.error(
                        "INVALID_UNIT",
                        "quantity conversion exceeds the supported range",
                    ));
                }
                ValueType::Scalar(dimension)
            }
        };
        let mut expr = Expr::Binary(op, Box::new(lhs.expr), Box::new(rhs.expr));
        if conversion != 1.0 {
            expr = Expr::Binary(
                Multiply,
                Box::new(expr),
                Box::new(Expr::Literal(Value::Scalar(conversion))),
            );
        }
        Ok(Typed { expr, ty })
    }

    /// Compile an atomic value, delimited expression, or observation. Runtime names are resolved to
    /// slots before leaving this boundary.
    ///
    /// # Parameters
    /// - `self`: Cursor positioned at the first character of an operand.
    ///
    /// # Returns
    /// A typed primary subtree.
    ///
    /// # Errors
    /// Reports invalid syntax, missing runtime scope, unknown names, duplicate selectors, or
    /// incompatible arguments.
    fn primary(&mut self) -> Result<Typed, Diagnostic> {
        // Parentheses reenter precedence parsing with the same shared depth budget.
        if self.punct(symbol::OPEN_PAREN) {
            let result = self.expression(0)?;
            self.require(symbol::CLOSE_PAREN)?;
            return Ok(result);
        }
        // Keep temporary operands for other productions out of recursive parenthesis frames.
        if self.punct(symbol::OPEN_BRACKET) {
            return self.vector();
        }
        if let Some(value) = self.number()? {
            return Ok(value.literal());
        }
        // Dispatch after lexing a full name so identifiers cannot match keyword prefixes.
        let id = self.identifier()?;
        if self.punct('.') {
            let member = self.identifier()?;
            return match id {
                word::SELF => self.observation(word::STATE, member),
                word::FIELD_ACCESS => self.observation(word::FIELD, member),
                word::CONTROL_ACCESS => {
                    if !self.runtime()?.controls.contains_key(member) {
                        return Err(
                            self.error("UNKNOWN_REFERENCE", format!("unknown control {member}"))
                        );
                    }
                    Ok(Typed {
                        expr: Expr::Control(member.into()),
                        ty: ValueType::Scalar(Dimension::SCALAR),
                    })
                }
                _ => Ok((self.parameter)(&format!("{id}.{member}"), self.depth)?.literal()),
            };
        }
        match id {
            word::GRADIENT_CALL if self.rest.trim_start().starts_with('(') => {
                self.named_value(word::GRADIENT)
            }
            // Recursive calls bypass the frame that resolves nonrecursive observations.
            word::MIN => self.minimum(),
            word::NEAREST => self.nearest(),
            _ if id.as_bytes()[0].is_ascii_lowercase() && self.punct('(') => self.call(id),
            _ => self.named_value(id),
        }
    }

    /// Compile the three scalar components of a dimensionless vector after its opening bracket.
    ///
    /// # Parameters
    /// - `self`: Cursor positioned before the first vector component.
    ///
    /// # Returns
    /// A vector in x, y, z source order.
    ///
    /// # Errors
    /// Reports invalid components, dimensions, or delimiters.
    fn vector(&mut self) -> Result<Typed, Diagnostic> {
        // Start a fresh precedence level for each coordinate. Its separator ends that expression.
        let x = self.expression(0)?;
        self.require(symbol::COMMA)?;
        let y = self.expression(0)?;
        self.require(symbol::COMMA)?;
        let z = self.expression(0)?;
        self.require(symbol::CLOSE_BRACKET)?;
        // Preserve syntax-error precedence by checking types after all delimiters are confirmed.
        for coordinate in [&x, &y, &z] {
            self.require_type(coordinate, ValueType::Scalar(Dimension::SCALAR))?;
        }
        // Keep source axis order for later evaluation against cell coordinates.
        Ok(Typed {
            expr: Expr::Vector([Box::new(x.expr), Box::new(y.expr), Box::new(z.expr)]),
            ty: ValueType::Vector,
        })
    }

    /// Resolve a named literal, observation with no expression operands, or local binding.
    ///
    /// # Parameters
    /// - `self`: Cursor positioned after the source name.
    /// - `id`: Complete identifier or built-in value name.
    ///
    /// # Returns
    /// Typed literal, observation, or local reference.
    ///
    /// # Errors
    /// Reports missing scope, unresolved names, and malformed arguments.
    fn named_value(&mut self, id: &str) -> Result<Typed, Diagnostic> {
        let (expr, ty) = match id {
            word::TRUE | word::FALSE => (
                Expr::Literal(Value::Bool(id == word::TRUE)),
                ValueType::Bool,
            ),
            word::AGE | word::TIME_STEP => {
                self.runtime()?;
                let expr = if id == word::AGE {
                    Expr::Age
                } else {
                    Expr::TimeStep
                };
                (expr, ValueType::Scalar(Dimension::TIME))
            }
            word::STATE | word::FIELD | word::GRADIENT | word::CONTAINED => {
                self.require(symbol::OPEN_PAREN)?;
                let arg = self.identifier()?;
                self.require(symbol::CLOSE_PAREN)?;
                return self.observation(id, arg);
            }
            word::INSIDE => {
                let scope = self.runtime()?;
                self.require(symbol::OPEN_PAREN)?;
                let target = if self.punct(symbol::CLOSE_PAREN) {
                    None
                } else {
                    let arg = self.identifier()?;
                    self.require(symbol::CLOSE_PAREN)?;
                    Some(self.slot(scope.types.iter().copied(), arg, "agent type")?)
                };
                (Expr::Inside(target), ValueType::Bool)
            }
            _ => {
                if let Some(bound) = self.bindings.get(id) {
                    if !charge_argument(&bound.expr, &mut self.remaining, 0) {
                        return Err(
                            self.error("EXPANSION_LIMIT", "function expansion is too large")
                        );
                    }
                    return Ok(bound.clone());
                }
                if let Some((slot, (_, ty))) = self.scope.and_then(|scope| {
                    scope
                        .locals
                        .iter()
                        .enumerate()
                        .find(|(_, (name, _))| name == id)
                }) {
                    (Expr::Local(slot), *ty)
                } else {
                    // A forward reference may start another parser on this stack.
                    return Ok((self.parameter)(id, self.depth)?.literal());
                }
            }
        };
        Ok(Typed { expr, ty })
    }

    fn observation(&self, id: &str, arg: &str) -> Result<Typed, Diagnostic> {
        let scope = self.runtime()?;
        let (expr, ty) = match id {
            word::STATE => {
                let i = self.slot(
                    scope.states.iter().map(|slot| slot.name.as_str()),
                    arg,
                    "state slot",
                )?;
                (Expr::State(i), scope.states[i].value_type)
            }
            word::FIELD | word::GRADIENT => {
                let i = self.slot(
                    scope.fields.iter().map(|field| field.name.as_str()),
                    arg,
                    "field",
                )?;
                if id == word::FIELD {
                    (Expr::Field(i), ValueType::Scalar(Dimension::CONCENTRATION))
                } else {
                    (Expr::Gradient(i), ValueType::Vector)
                }
            }
            _ => (
                Expr::Contained(self.slot(scope.types.iter().copied(), arg, "agent type")?),
                ValueType::Agent,
            ),
        };
        Ok(Typed { expr, ty })
    }

    // Bind typed arguments by value. The body sees only its parameters and model
    // constants, never the calling rule's locals or implicit actor/field scope.
    fn call(&mut self, id: &str) -> Result<Typed, Diagnostic> {
        let (key, function) = self
            .functions
            .get_key_value(id)
            .ok_or_else(|| self.error("UNKNOWN_REFERENCE", format!("unknown function {id}")))?;
        if self.calls.contains(&id) || self.calls.len() >= 16 {
            return Err(self.error(
                "FUNCTION_DEPTH",
                format!("recursive or excessively nested function {id}"),
            ));
        }
        let span = self.span.clone();
        let arity = || {
            Diagnostic::new(
                "FUNCTION_ARITY",
                span.clone(),
                format!("{id} expects {} arguments", function.args.len()),
            )
        };
        let mut bindings = HashMap::new();
        for (i, arg) in function.args.iter().enumerate() {
            if (i > 0 && !self.punct(',')) || self.rest.trim_start().starts_with(')') {
                return Err(arity());
            }
            bindings.insert(arg.as_str(), self.expression(0)?);
        }
        if !self.punct(')') {
            return Err(arity());
        }
        let remaining = self
            .remaining
            .checked_sub(1)
            .ok_or_else(|| self.error("EXPANSION_LIMIT", "too many function calls"))?;
        let mut body = Parser::new(
            &function.body,
            function.span.clone(),
            None,
            self.depth,
            self.functions,
            self.parameter,
        );
        body.bindings = bindings;
        body.calls = self.calls.clone();
        body.calls.push(key);
        body.remaining = remaining;
        let result = body.finish()?;
        self.remaining = body.remaining;
        Ok(result)
    }

    /// Parse a minimum call. Keep its recursive operands off the stack of unrelated named values.
    ///
    /// # Parameters
    /// - `self`: Cursor positioned after the minimum keyword.
    ///
    /// # Returns
    /// Typed minimum with the shared dimension of both operands.
    ///
    /// # Errors
    /// Reports malformed delimiters, invalid arguments, or incompatible dimensions.
    fn minimum(&mut self) -> Result<Typed, Diagnostic> {
        // A complete call must supply both operands and its closing delimiter.
        self.require(symbol::OPEN_PAREN)?;
        let lhs = self.expression(0)?;
        self.require(symbol::COMMA)?;
        let rhs = self.expression(0)?;
        self.require(symbol::CLOSE_PAREN)?;
        // Apply the same dimension checks as the other binary operators.
        self.binary(BinaryOp::Min, lhs, rhs)
    }

    /// Parse an ordered nearest-type selector and a distance in length units. Keep selector
    /// bookkeeping in this frame so a named constant read does not reserve it.
    ///
    /// # Parameters
    /// - `self`: Cursor positioned after the nearest keyword.
    ///
    /// # Returns
    /// A typed agent observation with a runtime distance expression.
    ///
    /// # Errors
    /// Reports missing runtime scope, invalid or duplicate types, or an invalid distance.
    fn nearest(&mut self) -> Result<Typed, Diagnostic> {
        // Resolve type names before recursively parsing the distance operand.
        let scope = self.runtime()?;
        self.require(symbol::OPEN_PAREN)?;
        // A bracketed selector can name several types. The unbracketed form consumes one.
        let list = self.punct(symbol::OPEN_BRACKET);
        let mut types = Vec::new();
        loop {
            let arg = self.identifier()?;
            let slot = self.slot(scope.types.iter().copied(), arg, "agent type")?;
            // Reject repeated names before compiling the selector into stable type slots.
            if types.contains(&slot) {
                return Err(self.error(
                    "DUPLICATE_REFERENCE",
                    format!("duplicate Nearest type {arg}"),
                ));
            }
            types.push(slot);
            if !list || !self.punct(symbol::COMMA) {
                break;
            }
        }
        if list {
            self.require(symbol::CLOSE_BRACKET)?;
        }
        // The distance follows the entire selector, regardless of how many types it names.
        self.require(symbol::COMMA)?;
        let distance = self.expression(0)?;
        self.require_type(&distance, ValueType::Scalar(Dimension::LENGTH))?;
        self.require(symbol::CLOSE_PAREN)?;
        // Retain the distance expression for evaluation against the starting world.
        Ok(Typed {
            expr: Expr::Nearest(types, Box::new(distance.expr)),
            ty: ValueType::Agent,
        })
    }

    /// Require an observation scope before loading world-dependent operands. Static initializers use
    /// the same syntax parser with this scope absent.
    ///
    /// # Parameters
    /// - `self`: Parser carrying its static or dynamic context.
    ///
    /// # Returns
    /// The borrowed observation namespace.
    ///
    /// # Errors
    /// Reports an attempted runtime read in a static expression.
    fn runtime(&self) -> Result<&'s Scope<'s>, Diagnostic> {
        self.scope.ok_or_else(|| {
            self.error(
                "RUNTIME_EXPRESSION",
                "runtime observations are unavailable in configuration and initializers",
            )
        })
    }

    /// Resolve one name to its index in an ordered namespace. This compiler step keeps runtime
    /// evaluation free of authored string lookups.
    ///
    /// # Parameters
    /// - `self`: Parser carrying the expression range.
    /// - `names`: Candidate names in runtime slot order.
    /// - `id`: Source identifier to resolve.
    /// - `kind`: Namespace label used in diagnostics.
    ///
    /// # Returns
    /// The matching index in its original order.
    ///
    /// # Errors
    /// Reports a missing reference with its namespace.
    fn slot<'n>(
        &self,
        mut names: impl Iterator<Item = &'n str>,
        id: &str,
        kind: &str,
    ) -> Result<usize, Diagnostic> {
        names
            .position(|name| name == id)
            .ok_or_else(|| self.error("UNKNOWN_REFERENCE", format!("unknown {kind} {id}")))
    }

    /// Read a decimal literal with an optional scientific exponent and unit. Prefer the longest
    /// complete unit that ends at a valid token boundary.
    ///
    /// # Parameters
    /// - `self`: Cursor positioned before a possible numeric literal.
    ///
    /// # Returns
    /// A canonical typed constant, or absence if no numeric literal starts here.
    ///
    /// # Errors
    /// Reports a malformed fractional part or a nonfinite result.
    fn number(&mut self) -> Result<Option<Constant>, Diagnostic> {
        let rest = self.rest.trim_start();
        let (mantissa_end, end) = quantity::decimal_prefix(rest);
        if rest[..mantissa_end].ends_with(symbol::DECIMAL_POINT) {
            return Err(self.error(
                "INVALID_EXPRESSION",
                "a decimal point requires following digits",
            ));
        }
        if end == 0 {
            return Ok(None);
        }
        // Keep whitespace outside the mantissa so a later parser can distinguish units and operators.
        let (number, after) = rest.split_at(end);
        let suffix = after.trim_start();
        let mut dimension = Dimension::SCALAR;
        let mut scale = 1.0;
        self.rest = after;
        if !suffix.starts_with(unit::UNITLESS_NUMERATOR) || suffix.len() != after.len() {
            let candidate = suffix
                .find(|ch: char| {
                    !ch.is_ascii_alphanumeric()
                        && ch != unit::MICRO_SYMBOL
                        && !matches!(
                            ch,
                            symbol::MULTIPLY
                                | symbol::SLASH
                                | symbol::OPEN_PAREN
                                | symbol::CLOSE_PAREN
                        )
                })
                .map_or(suffix, |i| &suffix[..i]);
            for boundary in candidate
                .char_indices()
                .map(|(i, _)| i)
                .chain([candidate.len()])
                .rev()
            {
                if boundary == 0
                    || suffix[boundary..]
                        .chars()
                        .next()
                        .is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == unit::MICRO_SYMBOL)
                {
                    continue;
                }
                if let Some((unit_dimension, coherent_scale)) =
                    compound_unit(&candidate[..boundary])
                {
                    dimension = unit_dimension;
                    scale = coherent_scale / canonical_scale(dimension);
                    self.rest = &suffix[boundary..];
                    break;
                }
            }
        }
        let value = number.parse::<f64>().unwrap_or(f64::NAN) * scale;
        if !value.is_finite() {
            return Err(self.error(
                "INVALID_EXPRESSION",
                "number is outside the finite model range",
            ));
        }
        Ok(Some(Constant {
            value: Value::Scalar(value),
            ty: ValueType::Scalar(dimension),
        }))
    }
}

/// Recognize the continuation characters used to distinguish words from name prefixes. Initial-letter
/// requirements are checked by the identifier parser.
///
/// # Parameters
/// - `ch`: Character being considered for a name.
///
/// # Returns
/// Whether the character can continue a name.
fn identifier_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, symbol::UNDERSCORE | symbol::MINUS)
}

/// Combine dimension exponents without wrapping. Scalar multiplication adds exponents and division
/// subtracts them.
///
/// # Parameters
/// - `lhs`: Left factor's physical dimension.
/// - `rhs`: Right factor's physical dimension.
/// - `divide`: Whether the right factor is a divisor.
///
/// # Returns
/// The combined dimension, or absence when an exponent overflows.
fn combine(lhs: Dimension, rhs: Dimension, divide: bool) -> Option<Dimension> {
    let mut result = [0; 4];
    for (slot, (left, right)) in result.iter_mut().zip(lhs.0.into_iter().zip(rhs.0)) {
        *slot = if divide {
            left.checked_sub(right)?
        } else {
            left.checked_add(right)?
        };
    }
    Some(Dimension(result))
}

/// Relate the engine's micromolar basis to the coherent fmol per cubic micrometer basis. Products
/// outside the concentration family retain their native length, amount, time, and force axes.
///
/// # Parameters
/// - `dimension`: Exponents of the quantity in the expression algebra.
///
/// # Returns
/// The scale from canonical to coherent units.
fn canonical_scale(dimension: Dimension) -> f64 {
    let [length, _, amount, _] = dimension.0;
    let powers = if amount > 0 && length <= -3 {
        amount.min(-(length / 3))
    } else if amount < 0 && length >= 3 {
        amount.max(-(length / 3))
    } else {
        0
    };
    1e-6f64.powi(i32::from(powers))
}

/// Read a unit product or quotient as a single literal suffix. Parentheses disambiguate a denominator
/// with multiple factors.
///
/// # Parameters
/// - `text`: Candidate unit spelling without whitespace.
///
/// # Returns
/// Physical dimensions and scale to coherent units, when recognized.
fn compound_unit(text: &str) -> Option<(Dimension, f64)> {
    let Some((numerator, denominator)) = text.split_once(symbol::SLASH) else {
        return unit_product(text);
    };
    let (left, scale) = if numerator == unit::UNITLESS_NUMERATOR {
        (Dimension::SCALAR, 1.0)
    } else {
        unit_product(numerator)?
    };
    let right = denominator
        .strip_prefix(symbol::OPEN_PAREN)
        .and_then(|items| items.strip_suffix(symbol::CLOSE_PAREN));
    if right.is_none() && denominator.contains(symbol::MULTIPLY) {
        return None;
    }
    let (right, divisor) = unit_product(right.unwrap_or(denominator))?;
    Some((combine(left, right, true)?, scale / divisor))
}

/// Combine metric unit factors and their optional positive integer powers. Check exponent arithmetic
/// and finite scales before using a literal in a model.
///
/// # Parameters
/// - `text`: Unit factors separated by the shared multiplication token.
///
/// # Returns
/// Dimensions and coherent scale of the product, or absence for an invalid or unrepresentable
/// spelling.
fn unit_product(text: &str) -> Option<(Dimension, f64)> {
    let mut combined = Dimension::SCALAR;
    let mut scale = 1.0;
    for factor in text.split(symbol::MULTIPLY) {
        let end = factor
            .find(|ch: char| ch.is_ascii_digit())
            .unwrap_or(factor.len());
        let (unit_text, power) = factor.split_at(end);
        let power = if power.is_empty() {
            1i16
        } else if power.starts_with(symbol::ZERO_DIGIT) {
            return None;
        } else {
            power.parse().ok()?
        };
        let possibilities = [
            (unit::METER, 1e-6, Dimension::LENGTH, 1.0),
            (unit::LITER, 1.0, Dimension([3, 0, 0, 0]), 1e15),
            (unit::MOLAR, 1.0, Dimension::CONCENTRATION, 1.0),
            (unit::MOLE, 1e-15, Dimension::AMOUNT, 1.0),
            (unit::NEWTON, 1e-9, Dimension::FORCE, 1.0),
        ];
        let (dimension, factor_scale) = if let Some(time) = quantity::minutes(unit_text) {
            (Dimension::TIME, time)
        } else {
            possibilities
                .into_iter()
                .find_map(|(base, canonical, dimension, multiplier)| {
                    quantity::metric(unit_text, base, canonical)
                        .map(|scale| (dimension, scale * multiplier))
                })?
        };
        let mut powers = [0; 4];
        for (slot, exponent) in powers.iter_mut().zip(dimension.0) {
            *slot = exponent.checked_mul(power)?;
        }
        combined = combine(combined, Dimension(powers), false)?;
        scale *= factor_scale.powi(i32::from(power));
    }
    (scale.is_finite() && scale > 0.0).then_some((combined, scale))
}

/// Fold a typed static expression once and retain its inferred dimensions. Call this before
/// committing parameters and initial state values.
///
/// # Parameters
/// - `typed`: Expression lowered without a runtime scope.
/// - `span`: Original byte range used to report folding errors.
///
/// # Returns
/// A finite value and its original type.
///
/// # Errors
/// Reports a nonfinite expression or one that cannot be evaluated as a constant.
fn constant(typed: Typed, span: Range<usize>) -> Result<Constant, Diagnostic> {
    let value = evaluate(&typed.expr).ok_or_else(|| {
        Diagnostic::new(
            "INVALID_EXPRESSION",
            span,
            "constant expression must produce a finite value",
        )
    })?;
    Ok(Constant {
        value,
        ty: typed.ty,
    })
}

/// Evaluate the static subset using the same Boolean short-circuit order as runtime expressions. The
/// caller turns absent results into a source diagnostic.
///
/// # Parameters
/// - `expr`: Typed tree after constant substitution.
///
/// # Returns
/// The folded value, or absence for a runtime-dependent or nonfinite expression.
fn evaluate(expr: &Expr) -> Option<Value> {
    use BinaryOp::*;
    let number = |value: &Expr| match evaluate(value)? {
        Value::Scalar(value) => Some(value),
        _ => None,
    };
    let boolean = |value: &Expr| match evaluate(value)? {
        Value::Bool(value) => Some(value),
        _ => None,
    };
    // Reject each intermediate nonfinite scalar before a later operation could hide it.
    let finite = |value: f64| value.is_finite().then_some(Value::Scalar(value));
    match expr {
        Expr::Literal(value) => Some(*value),
        Expr::Unary(UnaryOp::Negate, value) => finite(-number(value)?),
        Expr::Unary(UnaryOp::Not, value) => Some(Value::Bool(!boolean(value)?)),
        Expr::Vector([x, y, z]) => Some(Value::Vector([number(x)?, number(y)?, number(z)?])),
        Expr::Binary(And, x, y) => Some(Value::Bool(boolean(x)? && boolean(y)?)),
        Expr::Binary(Or, x, y) => Some(Value::Bool(boolean(x)? || boolean(y)?)),
        Expr::Binary(Equal, x, y) => Some(Value::Bool(evaluate(x)? == evaluate(y)?)),
        Expr::Binary(NotEqual, x, y) => Some(Value::Bool(evaluate(x)? != evaluate(y)?)),
        Expr::Binary(op, x, y) => {
            let (x, y) = (number(x)?, number(y)?);
            match op {
                Add => finite(x + y),
                Subtract => finite(x - y),
                Multiply => finite(x * y),
                Divide => finite(x / y),
                Min => finite(x.min(y)),
                Less => Some(Value::Bool(x < y)),
                LessEqual => Some(Value::Bool(x <= y)),
                Greater => Some(Value::Bool(x > y)),
                GreaterEqual => Some(Value::Bool(x >= y)),
                _ => None,
            }
        }
        _ => None,
    }
}

// Repeated arguments can otherwise multiply the size of the lowered tree exponentially.
fn charge_argument(expr: &Expr, remaining: &mut usize, depth: usize) -> bool {
    if *remaining == 0 || depth >= MAX_EXPRESSION_DEPTH {
        return false;
    }
    *remaining -= 1;
    let mut visit = |child: &Expr| charge_argument(child, remaining, depth + 1);
    match expr {
        Expr::Nearest(_, a) | Expr::Exists(a) | Expr::Unary(_, a) => visit(a),
        Expr::Binary(_, a, b) => visit(a) && visit(b),
        Expr::Vector(v) => v.iter().all(|e| visit(e)),
        _ => true,
    }
}
