//! Type-check authored expressions and lower names to immutable model slots.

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
use std::{collections::HashMap, ops::Range};

pub(super) type Parameters = HashMap<String, Constant>;

#[derive(Clone, Copy)]
pub(super) struct Constant {
    pub value: Value,
    pub ty: ValueType,
}

struct Typed {
    expr: Expr,
    ty: ValueType,
}

impl Constant {
    fn literal(self) -> Typed {
        Typed {
            expr: Expr::Literal(self.value),
            ty: self.ty,
        }
    }
}

/// Compile configuration expressions using a forward-resolving parameter namespace.
pub(super) fn parameters(node: &Node) -> Result<Parameters, Diagnostic> {
    let bindings = Section::body(node)?;
    let mut declarations = HashMap::new();
    let mut spans = super::DeclarationSpans::new();
    for binding in bindings {
        let id = name(binding, &binding.head)?;
        super::unique(binding, &mut spans, id)?;
        value(binding)?;
        declarations.insert(id, binding);
    }
    let mut values = Parameters::new();
    let mut resolving = Vec::new();
    for binding in bindings {
        resolve_parameter(
            &binding.head,
            &declarations,
            &mut values,
            &mut resolving,
            &binding.span,
        )?;
    }
    Ok(values)
}

fn resolve_parameter(
    id: &str,
    declarations: &HashMap<&str, &Node>,
    values: &mut Parameters,
    resolving: &mut Vec<String>,
    span: &Range<usize>,
) -> Result<Constant, Diagnostic> {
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
    resolving.push(id.to_owned());
    let (text, value_span) = value(binding)?;
    let result = Parser::new(text, value_span.clone(), None, &mut |id| {
        resolve_parameter(id, declarations, values, resolving, &value_span)
    })
    .finish()?;
    let result = constant(result, value_span)?;
    resolving.pop();
    values.insert(id.to_owned(), result);
    Ok(result)
}

/// Compile a pure value using already resolved parameters.
pub(super) fn initializer(node: &Node, params: &Parameters) -> Result<Constant, Diagnostic> {
    let (text, span) = value(node)?;
    static_value(text, span, params)
}

fn static_value(
    text: &str,
    span: Range<usize>,
    params: &Parameters,
) -> Result<Constant, Diagnostic> {
    let mut get = |id: &str| {
        params.get(id).copied().ok_or_else(|| {
            Diagnostic::new(
                "UNKNOWN_REFERENCE",
                span.clone(),
                format!("unknown parameter {id}"),
            )
        })
    };
    constant(
        Parser::new(text, span.clone(), None, &mut get).finish()?,
        span,
    )
}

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

/// Lower a dimensional pair or vector with the grammar's common trailing unit.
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
    pub states: &'a [StateSlot],
    pub locals: &'a [(String, ValueType)],
    pub types: &'a [&'a str],
    pub fields: &'a [Field],
}

pub(super) fn compile(
    text: &str,
    span: Range<usize>,
    scope: &Scope<'_>,
    params: &Parameters,
    expected: Option<ValueType>,
) -> Result<(Expr, ValueType), Diagnostic> {
    let mut get = |id: &str| {
        params.get(id).copied().ok_or_else(|| {
            Diagnostic::new(
                "UNKNOWN_REFERENCE",
                span.clone(),
                format!("unknown parameter or observation {id}"),
            )
        })
    };
    let typed = Parser::new(text, span.clone(), Some(scope), &mut get).finish()?;
    if expected.is_some_and(|expected| typed.ty != expected) {
        return Err(Diagnostic::new(
            "TYPE_MISMATCH",
            span,
            format!("expected {:?}, got {:?}", expected.unwrap(), typed.ty),
        ));
    }
    Ok((typed.expr, typed.ty))
}

struct Parser<'a, 's, 'p, F> {
    rest: &'a str,
    span: Range<usize>,
    scope: Option<&'s Scope<'s>>,
    parameter: &'p mut F,
    depth: usize,
}

impl<'a, 's, 'p, F> Parser<'a, 's, 'p, F>
where
    F: FnMut(&str) -> Result<Constant, Diagnostic>,
{
    fn new(
        rest: &'a str,
        span: Range<usize>,
        scope: Option<&'s Scope<'s>>,
        parameter: &'p mut F,
    ) -> Self {
        Self {
            rest,
            span,
            scope,
            parameter,
            depth: 0,
        }
    }

    fn error(&self, code: &'static str, message: impl Into<String>) -> Diagnostic {
        Diagnostic::new(code, self.span.clone(), message)
    }

    fn finish(mut self) -> Result<Typed, Diagnostic> {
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

    fn punct(&mut self, token: char) -> bool {
        let rest = self.rest.trim_start();
        if let Some(suffix) = rest.strip_prefix(token) {
            self.rest = suffix;
            return true;
        }
        false
    }

    fn require(&mut self, token: char) -> Result<(), Diagnostic> {
        self.punct(token)
            .then_some(())
            .ok_or_else(|| self.error("INVALID_EXPRESSION", format!("expected {token:?}")))
    }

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

    /// Pratt parser. Larger binding powers bind more tightly.
    fn expression(&mut self, minimum: u8) -> Result<Typed, Diagnostic> {
        if self.depth >= 128 {
            return Err(self.error("INVALID_EXPRESSION", "expression nesting exceeds 128"));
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

    fn require_type(&self, value: &Typed, expected: ValueType) -> Result<(), Diagnostic> {
        if value.ty == expected {
            return Ok(());
        }
        Err(self.error(
            "TYPE_MISMATCH",
            format!("expected {expected:?}, got {:?}", value.ty),
        ))
    }

    fn numeric(&self, value: &Typed) -> Result<Dimension, Diagnostic> {
        match value.ty {
            ValueType::Scalar(dimension) => Ok(dimension),
            _ => Err(self.error("TYPE_MISMATCH", "expected a numeric quantity")),
        }
    }

    fn binary(&self, op: BinaryOp, lhs: Typed, rhs: Typed) -> Result<Typed, Diagnostic> {
        use BinaryOp::*;
        let mut conversion = 1.0;
        let ty = match op {
            And | Or => {
                self.require_type(&lhs, ValueType::Bool)?;
                self.require_type(&rhs, ValueType::Bool)?;
                ValueType::Bool
            }
            Equal | NotEqual if lhs.ty == ValueType::Bool => {
                self.require_type(&rhs, ValueType::Bool)?;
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

    fn primary(&mut self) -> Result<Typed, Diagnostic> {
        if self.punct(symbol::OPEN_PAREN) {
            let result = self.expression(0)?;
            self.require(symbol::CLOSE_PAREN)?;
            return Ok(result);
        }
        if self.punct(symbol::OPEN_BRACKET) {
            let x = self.expression(0)?;
            self.require(symbol::COMMA)?;
            let y = self.expression(0)?;
            self.require(symbol::COMMA)?;
            let z = self.expression(0)?;
            self.require(symbol::CLOSE_BRACKET)?;
            for coordinate in [&x, &y, &z] {
                self.require_type(coordinate, ValueType::Scalar(Dimension::SCALAR))?;
            }
            return Ok(Typed {
                expr: Expr::Vector([Box::new(x.expr), Box::new(y.expr), Box::new(z.expr)]),
                ty: ValueType::Vector,
            });
        }
        if let Some(value) = self.number()? {
            return Ok(value.literal());
        }
        let id = self.identifier()?;
        let (expr, ty) = match id {
            word::TRUE | word::FALSE => (
                Expr::Literal(Value::Bool(id == word::TRUE)),
                ValueType::Bool,
            ),
            word::MIN => {
                self.require(symbol::OPEN_PAREN)?;
                let lhs = self.expression(0)?;
                self.require(symbol::COMMA)?;
                let rhs = self.expression(0)?;
                self.require(symbol::CLOSE_PAREN)?;
                return self.binary(BinaryOp::Min, lhs, rhs);
            }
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
                let scope = self.runtime()?;
                self.require(symbol::OPEN_PAREN)?;
                let arg = self.identifier()?;
                self.require(symbol::CLOSE_PAREN)?;
                match id {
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
                        Expr::Contained(self.slot(
                            scope.types.iter().copied(),
                            arg,
                            "agent type",
                        )?),
                        ValueType::Agent,
                    ),
                }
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
            word::NEAREST => {
                let scope = self.runtime()?;
                self.require(symbol::OPEN_PAREN)?;
                let list = self.punct(symbol::OPEN_BRACKET);
                let mut types = Vec::new();
                loop {
                    let arg = self.identifier()?;
                    let slot = self.slot(scope.types.iter().copied(), arg, "agent type")?;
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
                self.require(symbol::COMMA)?;
                let distance = self.expression(0)?;
                self.require_type(&distance, ValueType::Scalar(Dimension::LENGTH))?;
                self.require(symbol::CLOSE_PAREN)?;
                (
                    Expr::Nearest(types, Box::new(distance.expr)),
                    ValueType::Agent,
                )
            }
            _ => {
                if let Some((slot, (_, ty))) = self.scope.and_then(|scope| {
                    scope
                        .locals
                        .iter()
                        .enumerate()
                        .find(|(_, (name, _))| name == id)
                }) {
                    (Expr::Local(slot), *ty)
                } else {
                    return Ok((self.parameter)(id)?.literal());
                }
            }
        };
        Ok(Typed { expr, ty })
    }

    fn runtime(&self) -> Result<&'s Scope<'s>, Diagnostic> {
        self.scope.ok_or_else(|| {
            self.error(
                "RUNTIME_EXPRESSION",
                "runtime observations are unavailable in configuration and initializers",
            )
        })
    }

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

    fn number(&mut self) -> Result<Option<Constant>, Diagnostic> {
        let rest = self.rest.trim_start();
        let mut end = rest.bytes().take_while(u8::is_ascii_digit).count();
        if rest[end..].starts_with(symbol::DECIMAL_POINT) {
            end += 1;
            let digits = rest[end..].bytes().take_while(u8::is_ascii_digit).count();
            if digits == 0 {
                return Err(self.error(
                    "INVALID_EXPRESSION",
                    "a decimal point requires following digits",
                ));
            }
            end += digits;
        }
        if end == 0 {
            return Ok(None);
        }
        if let Some(exponent) =
            rest[end..].strip_prefix([symbol::EXPONENT_LOWER, symbol::EXPONENT_UPPER])
        {
            let digits = exponent
                .strip_prefix([symbol::PLUS, symbol::MINUS])
                .unwrap_or(exponent);
            let count = digits.bytes().take_while(u8::is_ascii_digit).count();
            if count > 0 {
                end = rest.len() - digits.len() + count;
            }
        }
        let (mantissa, after) = rest.split_at(end);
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
        let value = mantissa.parse::<f64>().unwrap_or(f64::NAN) * scale;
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

fn identifier_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, symbol::UNDERSCORE | symbol::MINUS)
}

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

/// Relate the engine's micromolar basis to fmol/µm³ for compound calculations.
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
