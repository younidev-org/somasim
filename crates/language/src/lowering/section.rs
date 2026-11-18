//! Read checked properties from parsed blocks before constructing model values.
//!
//! The enclosing lowerer provides its accepted property and nested block names. This
//! module checks the input forms before converting individual values, so an unsupported
//! property cannot disappear and a repeated assignment cannot override an earlier one.
//! Nested lowerers still validate their complete headers and apply mechanism-specific
//! defaults. Keeping a borrowed scope preserves source order and lets diagnostics label
//! the value, child statement, or enclosing block that best identifies a failure.

// Keep source spans through literal conversion and report failures at the useful location.
use crate::{
    Diagnostic,
    ast::{Body, Node},
    quantity::{Unit, quantity, vector},
};

/// A validated view of a block's immediate children and original opening line.
/// The view borrows the parsed tree for `'a` so typed reads can reuse the same scope
/// and report diagnostics against the original bytes.
// Copying a view shares the same nodes across property reads.
#[derive(Clone, Copy)]
pub(super) struct Section<'a> {
    /// Opening node used to label a missing property when no child span exists.
    pub anchor: &'a Node,
    /// Accepted immediate children in source order. Nested contents are checked separately.
    pub items: &'a [Node],
}

// Keep shape and typed reads together so mechanism-specific lowerers share diagnostics.
impl<'a> Section<'a> {
    /// Check a block's immediate children against a fixed mechanism's schema. Use
    /// the resulting scope for typed reads and dispatch nested blocks to their own
    /// lowerers for complete head and body validation.
    ///
    /// # Parameters
    /// - `node`: Parsed node expected to contain a block.
    /// - `keys`: Complete names of accepted assignments, each allowed once.
    /// - `blocks`: Accepted first words of nested block headings.
    ///
    /// # Returns
    /// A view of the checked children in authored order and the enclosing node.
    ///
    /// # Errors
    /// Reports a non-block node, repeated assignment, or child outside the accepted
    /// shape or name list. Repeated assignments label the first occurrence as well.
    pub fn checked(node: &'a Node, keys: &[&str], blocks: &[&str]) -> Result<Self, Diagnostic> {
        // Reject an assignment or bare statement before trying to inspect children.
        let items = Self::body(node)?;
        // Remember the first assignment node so duplicate errors can label both locations.
        let mut seen = std::collections::HashMap::new();
        // Visit children in source order so the later duplicate carries the diagnostic.
        for item in items {
            // Require both the expected source form and a name accepted here.
            match &item.body {
                // Assignments must match an exact property name from this schema.
                Body::Value(..) if keys.contains(&item.head.as_str()) => {
                    // Reject a second assignment before either value is converted.
                    if let Some(first) = seen.insert(item.head.as_str(), item) {
                        // Highlight the later property, where the conflict was introduced.
                        return Err(at(item, "DUPLICATE_PROPERTY", "property appears twice")
                            // Keep the earlier assignment visible in the same excerpt.
                            .with_related(first.span.clone(), "first assigned here"));
                    }
                }
                // Validate the complete declaration head in its dedicated lowering function.
                Body::Block(_) if blocks.contains(&keyword(item)) => {}
                // Reject unhandled forms even if their spelling is valid in another section.
                _ => return Err(unsupported(item)),
            }
        }
        // Make typed reads available only after every immediate child passes the shape check.
        Ok(Self {
            // A missing child can only be labeled at the enclosing declaration.
            anchor: node,
            // Preserve source traversal order for nested declarations and use-site errors.
            items,
        })
    }

    /// Borrow the children of a block whose item schema is handled by the caller.
    /// Use this for statement lists such as measurements, which do their own dispatch.
    ///
    /// # Parameters
    /// - `node`: Parsed declaration expected to introduce an indented block.
    ///
    /// # Returns
    /// Its immediate children in source order, borrowed from `node`.
    ///
    /// # Errors
    /// Reports when the node is an assignment or bare statement.
    pub fn body(node: &'a Node) -> Result<&'a [Node], Diagnostic> {
        // Require the block delimiter even when the caller performs its own child checks.
        match &node.body {
            // Keep source nodes intact so the caller can diagnose individual statements.
            Body::Block(items) => Ok(items),
            // Label the would-be declaration because it never opened a block.
            _ => Err(at(node, "EXPECTED_BLOCK", "expected an indented block")),
        }
    }

    /// Find the first checked child with a matching complete name. Use this to
    /// probe for optional properties or select a nested singleton already checked by
    /// the caller. This lookup applies no defaults or value conversions.
    ///
    /// # Parameters
    /// - `self`: Scope checked for duplicate assignments.
    /// - `name`: Complete property or block name to match exactly.
    ///
    /// # Returns
    /// A borrowed matching child, or `None` if the name does not occur.
    pub fn find(self, name: &str) -> Option<&'a Node> {
        // Match full headings so similarly named children cannot satisfy the lookup.
        self.items.iter().find(|item| item.head == name)
    }

    /// Read a required property through a typed conversion. This provides a shared
    /// missing-property diagnostic while letting converters choose a more specific
    /// error for a supplied value.
    ///
    /// # Parameters
    /// - `self`: Checked scope expected to contain the property.
    /// - `name`: Exact property name.
    /// - `convert`: Conversion called once with the original node when present.
    ///
    /// # Returns
    /// The converted value.
    ///
    /// # Errors
    /// Reports a missing property at the enclosing block or propagates the converter's
    /// diagnostic for the supplied node.
    pub fn required<T>(
        self,
        name: &str,
        convert: impl FnOnce(&'a Node) -> Result<T, Diagnostic>,
    ) -> Result<T, Diagnostic> {
        // Locate the node before invoking the converter so omission gets its own error.
        let node = self
            // Only the exact assignment name satisfies the requirement.
            .find(name)
            // A missing property has no value span, so label its enclosing declaration.
            .ok_or_else(|| at(self.anchor, "MISSING_PROPERTY", format!("expected {name}")))?;
        // Give the converter the original node so it can choose the appropriate source span.
        convert(node)
    }

    /// Lower a required literal to canonical units after validating the block shape.
    /// Use this for scalar or dimensional values whose semantic range is checked later.
    ///
    /// # Parameters
    /// - `self`: Checked scope expected to contain the property.
    /// - `name`: Exact property name.
    /// - `unit`: Required dimension and its canonical storage unit.
    ///
    /// # Returns
    /// A finite number measured in the shared model's units.
    ///
    /// # Errors
    /// Reports a missing assignment, malformed literal, or incompatible unit.
    pub fn number(self, name: &str, unit: Unit) -> Result<f64, Diagnostic> {
        // Apply the same literal conversion and span selection used by optional properties.
        self.required(name, |node| number(node, unit))
    }

    /// Read a literal when present, leaving the default to the calling mechanism.
    /// A supplied invalid value still produces a diagnostic.
    ///
    /// # Parameters
    /// - `self`: Checked scope that may contain the property.
    /// - `name`: Exact property name.
    /// - `unit`: Required dimension and canonical unit for a supplied value.
    ///
    /// # Returns
    /// The converted number or `None` for omission.
    ///
    /// # Errors
    /// Reports an invalid supplied value.
    pub fn optional(self, name: &str, unit: Unit) -> Result<Option<f64>, Diagnostic> {
        // Separate omission from a conversion error so defaults apply only to omission.
        self.find(name).map(|node| number(node, unit)).transpose()
    }

    /// Read a fixed-size vector or pair in canonical units when the model stores
    /// exactly `N` components. One trailing unit applies to every component.
    ///
    /// # Parameters
    /// - `self`: Checked scope expected to contain the vector property.
    /// - `name`: Exact vector property name.
    /// - `unit`: Required dimension and canonical unit for each component.
    ///
    /// # Returns
    /// An array of `N` finite components in authored order.
    ///
    /// # Errors
    /// Reports a missing, malformed, or incompatible vector.
    pub fn vector<const N: usize>(self, name: &str, unit: Unit) -> Result<[f64; N], Diagnostic> {
        // Report omission separately from a wrong component count or unit.
        self.required(name, |node| {
            // Keep the right-hand span so vector syntax errors point at the supplied value.
            let (text, span) = value(node)?;
            // Convert all components with one unit and require the model's fixed arity.
            vector(text, unit).ok_or_else(|| {
                // Use a single diagnostic for failures in vector shape, values, and dimension.
                Diagnostic::new(
                    // Match the scalar conversion's stable code for literal failures.
                    "INVALID_UNIT",
                    // A present vector can be labeled more narrowly than its enclosing block.
                    span,
                    // Include the expected arity so the author can distinguish pairs from vectors.
                    format!("expected {N} components and a compatible unit for {name}"),
                )
            })
        })
    }

    /// Read an integer setting from the unitless numeric syntax. Use this for
    /// counts and execution parameters stored as `u32`. Validate the parsed value
    /// before casting so an out-of-range or fractional value cannot be silently changed.
    ///
    /// # Parameters
    /// - `self`: Checked scope expected to contain the setting.
    /// - `name`: Exact count or execution property name.
    ///
    /// # Returns
    /// The parsed nonnegative integer in the inclusive range `0..=u32::MAX`.
    ///
    /// # Errors
    /// Reports a missing assignment, invalid unitless literal, or parsed number
    /// that is fractional or outside the storage range.
    pub fn integer(self, name: &str) -> Result<u32, Diagnostic> {
        // Use the shared missing-property diagnostic before interpreting the number.
        self.required(name, |node| {
            // Counts accept the numeric literal grammar with no physical suffix.
            let count = number(node, Unit::Scalar)?;
            // Both u32 bounds are exact in f64. Check the range and fraction before casting.
            if (0.0..=f64::from(u32::MAX)).contains(&count) && count.fract() == 0.0 {
                // The checked cast preserves the parsed value without truncation or saturation.
                return Ok(count as u32);
            }
            // A valid numeric literal can still violate the integer setting's constraints.
            Err(at(
                // Point to the property whose storage requirements were violated.
                node,
                // Distinguish integer constraints from malformed literal or unit syntax.
                "INVALID_INTEGER",
                // Identify the setting that requires an in-range integer.
                format!("expected a nonnegative integer for {name}"),
            ))
        })
    }
}

/// Read an assignment and its right-hand source span. Use this when a property
/// has its own syntax and needs to report an error on the authored value.
///
/// # Parameters
/// - `node`: Parsed property expected to contain an assigned value.
///
/// # Returns
/// Borrowed logical value text and a copy of its original source byte range.
///
/// # Errors
/// Reports an unexpected block or statement.
pub(super) fn value(node: &Node) -> Result<(&str, std::ops::Range<usize>), Diagnostic> {
    // Require assignment syntax before exposing any text to a converter.
    match &node.body {
        // Keep the parsed text borrowed and give the caller an owned diagnostic range.
        Body::Value(text, span) => Ok((text, span.clone())),
        // Label the whole declaration because neither form provides a value span.
        _ => Err(at(node, "EXPECTED_VALUE", "expected an assigned value")),
    }
}

/// Lower one numeric literal using the dimension chosen by the enclosing mechanism.
/// Use this on a property node when canonical conversion can occur before shared
/// numerical validation.
///
/// # Parameters
/// - `node`: Parsed property expected to hold the literal.
/// - `unit`: Required dimension and its canonical storage unit.
///
/// # Returns
/// The finite numeric value in canonical units.
///
/// # Errors
/// Reports a missing assignment form, malformed literal, or incompatible unit.
pub(super) fn number(node: &Node, unit: Unit) -> Result<f64, Diagnostic> {
    // Extract the right-hand span so the converter can report a precise value error.
    let (text, span) = value(node)?;
    // Reject unsupported expression syntax and dimensions before storing the value.
    quantity(text, unit).ok_or_else(|| {
        // Report a conversion failure only when an assignment supplied text to convert.
        Diagnostic::new(
            // Use the same stable diagnostic family as vector conversion.
            "INVALID_UNIT",
            // Highlight the literal and its suffix rather than the property name.
            span,
            // Name the property whose schema determines the required dimension.
            format!("expected a literal with compatible units for {}", node.head),
        )
    })
}

/// Read the first word when choosing a lowering rule. The selected rule must
/// check any remaining header text before accepting the declaration.
///
/// # Parameters
/// - `node`: Parsed declaration or statement with a logical heading.
///
/// # Returns
/// Its first borrowed whitespace-delimited word, or an empty string for an empty head.
pub(super) fn keyword(node: &Node) -> &str {
    // Route dispatch by the keyword while leaving a possible name to the selected lowerer.
    node.head.split_whitespace().next().unwrap_or_default()
}

/// Attach a structured diagnostic to the full statement that introduced the error.
/// Use this for structural or reference failures that belong to the whole line.
///
/// # Parameters
/// - `node`: Source declaration or statement supplying the original byte range.
/// - `code`: Stable diagnostic identifier with static lifetime.
/// - `message`: Reason the input is rejected, stored as owned text.
///
/// # Returns
/// An owned diagnostic spanning the parsed node.
pub(super) fn at(node: &Node, code: &'static str, message: impl Into<String>) -> Diagnostic {
    // Copy the span so callers can propagate the diagnostic independently of the tree.
    Diagnostic::new(code, node.span.clone(), message)
}

/// Report a parsed construct with no lowering path in the current scope. Use this
/// after known forms are handled so unsupported source cannot yield a partial model.
///
/// # Parameters
/// - `node`: Parsed construct with no lowering in this context.
///
/// # Returns
/// A diagnostic with the source heading and its original byte range.
pub(super) fn unsupported(node: &Node) -> Diagnostic {
    // Attach the common diagnostic to the construct whose head or form failed dispatch.
    at(
        // Preserve the original statement span for display.
        node,
        // Keep unsupported constructs recognizable across lowering scopes.
        "UNSUPPORTED_CONSTRUCT",
        // Show the complete heading so extra tokens remain visible in the error.
        format!("{} is not supported here", node.head),
    )
}
