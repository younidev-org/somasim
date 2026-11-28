//! Stable diagnostics for checked engine inputs and rejected steps.
//!
//! Codes let callers identify failures after propagation through anyhow.
//! Context stays at the point of detection so a source validator can report
//! authored names while the engine can report resolved slots.

// Render contextual details while retaining a code callers can inspect.
use std::fmt;

/// Stable identifier for a rejected input or step.
// Compare and copy codes independently of the human-readable message.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiagnosticCode {
    /// Invalid domain bounds.
    InvalidDomain,
    /// Invalid physical step interval.
    InvalidTimeStep,
    /// Invalid grid geometry or mismatch with the world.
    InvalidGridGeometry,
    /// Invalid initial field concentration.
    InvalidInitialConcentration,
    /// Invalid fixed face concentration.
    InvalidBoundaryConcentration,
    /// Explicit diffusion or decay violates the stability bounds.
    UnstableTransport,
    /// Invalid resolved mechanics settings.
    InvalidMechanics,
    /// Invalid founder geometry or lifecycle parameters.
    InvalidPopulation,
    /// Invalid division ratio, threshold or axis.
    InvalidDivision,
    /// Invalid gradient-directed movement settings.
    InvalidChemotaxis,
    /// Invalid attack settings or population target.
    InvalidInteraction,
    /// Required field slot is missing or inactive.
    UnavailableField,
    /// Invalid exchange rate or field response threshold.
    InvalidFieldRule,
    /// Founder count or projected live count exceeds capacity.
    CellCapacity,
    /// The next completed-step index cannot be represented.
    StepIndexOverflow,
    /// Resolved rule data or a dynamically computed value is invalid.
    InvalidRuleValue,
}

// Attach context at the check site and keep rendered codes stable.
impl DiagnosticCode {
    /// Attach the relevant context and construct an error for propagation.
    ///
    /// # Parameters
    /// - `self`: Stable failure identifier.
    /// - `message`: Context such as input bounds, values or declaration paths.
    ///
    /// # Returns
    /// Typed error with its formatted context.
    pub fn error(self, message: impl fmt::Display) -> Diagnostic {
        // Store context once so the error can outlive the caller's input.
        Diagnostic {
            // Preserve the category for callers that downcast the error.
            code: self,
            // Materialize temporary format arguments before returning.
            message: message.to_string(),
        }
    }

    /// Return the stable spelling used in rendered diagnostics.
    ///
    /// # Parameters
    /// - `self`: Failure identifier to render.
    ///
    /// # Returns
    /// Uppercase code suitable for logs and user interfaces.
    pub const fn as_str(self) -> &'static str {
        // Keep the wire spelling independent of debug formatting.
        match self {
            // Identify invalid cubic domain limits.
            Self::InvalidDomain => "INVALID_DOMAIN",
            // Identify rejection of the physical step duration.
            Self::InvalidTimeStep => "INVALID_TIME_STEP",
            // Group shape and world-alignment failures under the grid category.
            Self::InvalidGridGeometry => "INVALID_GRID_GEOMETRY",
            // Distinguish the starting concentration from the fixed boundary value.
            Self::InvalidInitialConcentration => "INVALID_INITIAL_CONCENTRATION",
            // Identify the prescribed face reservoir as the failing input.
            Self::InvalidBoundaryConcentration => "INVALID_BOUNDARY_CONCENTRATION",
            // Report unstable explicit diffusion or decay.
            Self::UnstableTransport => "UNSTABLE_TRANSPORT",
            // Identify a force or integration setting rejected before stepping.
            Self::InvalidMechanics => "INVALID_MECHANICS",
            // Identify invalid founder geometry or lifecycle inputs.
            Self::InvalidPopulation => "INVALID_POPULATION",
            // Identify a rejected division policy.
            Self::InvalidDivision => "INVALID_DIVISION",
            // Identify invalid gradient-directed movement.
            Self::InvalidChemotaxis => "INVALID_CHEMOTAXIS",
            // Identify an invalid attack rule or target.
            Self::InvalidInteraction => "INVALID_INTERACTION",
            // Identify a dependency on a missing or inactive grid slot.
            Self::UnavailableField => "UNAVAILABLE_FIELD",
            // Identify invalid exchange or threshold settings.
            Self::InvalidFieldRule => "INVALID_FIELD_RULE",
            // Group seeding and projected birth capacity failures.
            Self::CellCapacity => "CELL_CAPACITY",
            // Identify exhaustion of the completed-step counter.
            Self::StepIndexOverflow => "STEP_INDEX_OVERFLOW",
            // Identify an invalid rule.
            Self::InvalidRuleValue => "INVALID_RULE_VALUE",
        }
    }
}

/// Engine failure with a stable code and contextual detail.
// Include the code and details when tracing an error chain.
#[derive(Debug)]
pub struct Diagnostic {
    /// Stable category available to callers even when the message changes.
    pub code: DiagnosticCode,
    /// Human-readable details about the failing input or operation.
    message: String,
}

// Keep the rendering convention in one place for all callers.
impl fmt::Display for Diagnostic {
    /// Render the severity, stable code and detail for a log or interface.
    ///
    /// # Parameters
    /// - `self`: Diagnostic returned to the caller.
    /// - `formatter`: Destination managed by Rust formatting.
    ///
    /// # Returns
    /// The destination's formatting result.
    ///
    /// # Errors
    /// Propagates a write failure from the formatter.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Keep error severity separate from the machine-readable code.
        write!(
            // Write directly to the caller’s formatting destination.
            formatter,
            // Separate severity and category from the contextual detail.
            "[ERROR] [{}] {}",
            // Use the stable spelling instead of the Rust variant name.
            self.code.as_str(),
            // Preserve the caller’s declaration path, value, or slot.
            self.message
        )
    }
}

// Preserve the diagnostic type inside anyhow error chains.
impl std::error::Error for Diagnostic {}
