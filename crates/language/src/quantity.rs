//! Convert literal values from parsed Soma properties into the shared model's units.
//!
//! The property schema supplies the required dimension, so the same text can be
//! accepted for one property and rejected for another. Constants in `syntax`
//! define spellings shared with the grammar. This module handles the literal
//! subset used by lowering, including a common suffix on a pair or vector.
//!
//! The model stores length in micrometers, time in minutes, concentration in
//! micromolar, and amount in femtomoles. Conversion checks compatible units and
//! finite results. The caller retains the source span for a diagnostic and
//! checks property-specific integer and range constraints separately.

// Read punctuation, unit spellings, and prefix scales from the source vocabulary.
use crate::syntax::{symbol, unit};

/// Required dimension of a literal property handled by fixed-mechanism lowering.
/// Each variant defines which suffixes are accepted and the model unit of the result.
// Pass the small schema tag by value when checking multiple literals.
#[derive(Clone, Copy)]
pub(crate) enum Unit {
    /// Unitless counts, ratios, probabilities, or vector components.
    Scalar,
    /// Positions and distances in micrometers.
    Length,
    /// Time in minutes.
    Time,
    /// Field concentration in micromolar.
    Concentration,
    /// Grid diffusivity in square micrometers per minute.
    Diffusivity,
    /// First-order change in inverse minutes.
    InverseTime,
    /// Spherical volume growth in cubic micrometers per minute.
    VolumeRate,
    /// Field supply or exchange in micromolar per minute.
    ConcentrationRate,
    /// Field exchange in femtomoles per minute.
    AmountRate,
}

/// Resolve a single literal to model units before checking the property's
/// allowed range. Accept an optional sign and decimal exponent on the number.
///
/// # Parameters
/// - `text`: Literal beginning with its number. A unit can immediately follow
///   the number or be separated by whitespace. A unit beginning with `1`
///   requires separation so the `1` is excluded from the number.
/// - `unit`: Required dimension, including whether the suffix must be empty.
///
/// # Returns
/// A finite `f64` in model units. Returns `None` for a malformed number, an
/// unrecognized or incompatible unit, or a nonfinite converted value.
pub(crate) fn quantity(text: &str, unit: Unit) -> Option<f64> {
    // Locate the end of the candidate mantissa before deciding if an `E` belongs to a unit.
    let end = text
        // Leave the structure of decimal points and signs to the floating-point parser.
        .find(|ch: char| {
            // Treat only ASCII decimal digits as part of the mantissa.
            !ch.is_ascii_digit()
                // Keep leading signs and decimal points in the candidate number.
                && !matches!(ch, symbol::PLUS | symbol::MINUS | symbol::DECIMAL_POINT)
        })
        // A bare number consumes the whole string.
        .unwrap_or(text.len());
    // Start the unit at the first character beyond the candidate mantissa.
    let mut suffix = &text[end..];
    // Keep the mantissa as the default number unless a complete exponent follows.
    let mut number = &text[..end];
    // Scientific notation attaches either exponent marker directly to the mantissa.
    if let Some(exponent) = suffix.strip_prefix([symbol::EXPONENT_LOWER, symbol::EXPONENT_UPPER]) {
        // Skip at most one exponent sign while looking for digits.
        let digits = exponent
            // Both positive and negative exponents are part of the numeric literal.
            .strip_prefix([symbol::PLUS, symbol::MINUS])
            // Unsigned exponents start with their first digit.
            .unwrap_or(exponent);
        // Count only consecutive ASCII digits, leaving the next byte for the unit.
        let count = digits.bytes().take_while(u8::is_ascii_digit).count();
        // An exponent needs at least one digit. This also leaves `E` available as a metric prefix.
        if count > 0 {
            // Include the marker and optional sign in the byte offset of the exponent's end.
            let split = text.len() - digits.len() + count;
            // Split at the first byte after the complete exponent, including a suffix if present.
            (number, suffix) = text.split_at(split);
        }
    }
    // Ignore whitespace between the number and unit and require a compatible scale.
    let scale = unit.scale(suffix.trim())?;
    // Parse the entire number, then multiply by the number of model units per authored unit.
    let value = number.parse::<f64>().ok()? * scale;
    // Reject overflow during parsing or scaling before it enters the shared model.
    value.is_finite().then_some(value)
}

/// Parse a literal vector or domain pair during property lowering. A single
/// suffix after the closing bracket supplies the unit for all components.
///
/// # Parameters
/// - `N`: Positive component count, such as two for bounds or three for a position.
/// - `text`: Bracketed, comma-separated scalar literals followed by their common unit.
/// - `unit`: Required dimension of the trailing unit.
///
/// # Returns
/// An array in authored order with components in model units. Returns `None`
/// for a malformed bracketed value, a wrong count, an incompatible unit, or
/// malformed or nonfinite components.
pub(crate) fn vector<const N: usize>(text: &str, unit: Unit) -> Option<[f64; N]> {
    // Separate bracket contents from the common unit before reading components.
    let (values, suffix) = text
        // Require the first character to start the bracketed literal.
        .strip_prefix(symbol::OPEN_BRACKET)?
        // Stop at the first closing bracket because literal components are flat.
        .split_once(symbol::CLOSE_BRACKET)?;
    // Resolve the unit once and reuse its scale for every component.
    let scale = unit.scale(suffix.trim())?;
    // Visit comma-separated entries in order, preserving empty entries for validation.
    let mut components = values.split(symbol::COMMA);
    // Reserve exactly the component count required by the property.
    let mut result = [0.0; N];
    // Consume one authored value per slot and reject premature exhaustion.
    for entry in &mut result {
        // Each component is dimensionless before the vector-wide unit is applied.
        let value = quantity(components.next()?.trim(), Unit::Scalar)? * scale;
        // Scaling can overflow even when the scalar parser accepted the component.
        if !value.is_finite() {
            // Discard the whole vector so no partial result escapes.
            return None;
        }
        // Preserve authored component order in the model array.
        *entry = value;
    }
    // Reject extra entries, including one left by a trailing comma.
    components.next().is_none().then_some(result)
}

// Keep suffix parsing behind the dimension selected by lowering.
impl Unit {
    /// Determine the conversion factor for a symbol in this property dimension.
    /// Use it before scaling a number. Compound rates divide a canonical
    /// numerator scale by the number of minutes represented by the denominator.
    ///
    /// # Parameters
    /// - `self`: Dimension selected by the property schema.
    /// - `symbol`: Unit spelling with outer whitespace trimmed and case preserved.
    ///
    /// # Returns
    /// The multiplier to canonical units, or `None` if dimensions differ.
    pub(crate) fn scale(self, symbol: &str) -> Option<f64> {
        // One micrometer is 10⁻⁶ meters. Reuse this scale for powers of length.
        let length = |symbol| metric(symbol, unit::METER, 1e-6);
        // Keep both concentration spellings consistent for concentrations and their rates.
        let concentration = |symbol: &str| {
            // A slash inside a concentration spells amount per volume, as in `nmol/L`.
            if let Some((numerator, denominator)) = symbol.split_once(symbol::SLASH) {
                // One micromolar is 10⁻⁶ mol/L. Convert the numerator to micromoles
                // and divide by the denominator's size in liters.
                return Some(
                    metric(numerator, unit::MOLE, 1e-6)? / metric(denominator, unit::LITER, 1.0)?,
                );
            }
            // A standalone molarity symbol converts from molar to micromolar directly.
            metric(symbol, unit::MOLAR, 1e-6)
        };
        // Interpret the suffix using the property's dimension to rule out unrelated units.
        match self {
            // A dimensionless literal must have no unit and keeps its numeric value.
            Self::Scalar => symbol.is_empty().then_some(1.0),
            // Convert one metric length to micrometers.
            Self::Length => length(symbol),
            // Convert authored time to minutes.
            Self::Time => minutes(symbol),
            // Convert either accepted concentration spelling to micromolar.
            Self::Concentration => concentration(symbol),
            // Both supported forms raise a length to a fixed power before dividing by time.
            Self::Diffusivity | Self::VolumeRate => {
                // The final slash delimits the time unit in both forms.
                let (base, time) = rate(symbol)?;
                // Use the property dimension to choose the required suffix and power.
                let power = if matches!(self, Self::Diffusivity) {
                    // Diffusivity requires an area, such as `um2`.
                    2
                } else {
                    // Volume growth requires a cubed length, such as `um3`.
                    3
                };
                // Convert the powered length and time into a canonical rate.
                Some(
                    // Strip the power before converting the underlying length unit.
                    length(base.strip_suffix(if power == 2 {
                        // Require a square suffix for diffusivity.
                        symbol::SQUARE_EXPONENT
                    } else {
                        // Require a cube suffix for volume growth.
                        symbol::CUBE_EXPONENT
                    })?)?
                    // Raise the whole length scale, including its prefix, to obtain µm² or µm³.
                    .powi(power)
                        // Divide by minutes per authored time unit to obtain a per-minute rate.
                        / time,
                )
            }
            // A first-order rate has the literal `1` as its numerator.
            Self::InverseTime => {
                // Resolve the denominator before checking the numerator spelling.
                let (base, time) = rate(symbol)?;
                // Inverting minutes per unit converts a rate in that unit to inverse minutes.
                (base == unit::UNITLESS_NUMERATOR).then_some(1.0 / time)
            }
            // Concentration rates normalize both concentration and time.
            Self::ConcentrationRate => {
                // Keep a slash inside the numerator intact, as in `nmol/L/min`.
                let (base, time) = rate(symbol)?;
                // Divide the micromolar conversion by minutes per denominator unit.
                Some(concentration(base)? / time)
            }
            // Amount rates convert moles directly and need no reference volume.
            Self::AmountRate => {
                // Separate the mole symbol and its prefix from the time denominator.
                let (base, time) = rate(symbol)?;
                // One femtomole is 10⁻¹⁵ mol. Divide the converted amount by minutes.
                Some(metric(base, unit::MOLE, 1e-15)? / time)
            }
        }
    }
}

/// Split a rate at its last slash so a concentration may contain a slash too.
/// Leave numerator validation to the caller that knows its dimension.
///
/// # Parameters
/// - `symbol`: Rate symbol with a final slash followed by a time unit.
///
/// # Returns
/// The trimmed numerator slice and minutes per denominator unit. Returns
/// `None` for a missing slash or an invalid time unit.
fn rate(symbol: &str) -> Option<(&str, f64)> {
    // Preserve earlier slashes as part of a potential concentration numerator.
    let (base, time) = symbol.rsplit_once(symbol::SLASH)?;
    // Pass the numerator back as a slice and express the denominator in minutes.
    Some((base.trim(), minutes(time.trim())?))
}

/// Get a time-unit multiplier for a time property or the denominator of a rate.
/// Recognize prefixed seconds and the fixed minute, hour, and day symbols.
///
/// # Parameters
/// - `symbol`: Time unit with case preserved and outer whitespace trimmed.
///
/// # Returns
/// The number of minutes per unit, or `None` for a non-time unit.
pub(crate) fn minutes(symbol: &str) -> Option<f64> {
    // Match customary time spellings before treating the symbol as prefixed seconds.
    match symbol {
        // Minutes are already in model units.
        unit::MINUTE => Some(1.0),
        // An hour contributes 60 model minutes.
        unit::HOUR => Some(60.0),
        // A day contributes 24 hours of 60 minutes each.
        unit::DAY => Some(1440.0),
        // Resolve the scale in seconds first, then divide by 60 seconds per minute.
        _ => Some(metric(symbol, unit::SECOND, 1.0)? / 60.0),
    }
}

/// Convert one optionally prefixed base symbol to a unit of the same dimension.
/// Express both magnitudes relative to the same unprefixed unit before dividing.
///
/// # Parameters
/// - `symbol`: Case-sensitive unit with at most one SI prefix.
/// - `base`: Expected unprefixed unit symbol, such as `m` or `mol`.
/// - `canonical`: Positive finite size of one model unit in unprefixed units.
///
/// # Returns
/// Conversion to the canonical unit, or `None` for an unknown unit or prefix.
pub(crate) fn metric(symbol: &str, base: &str, canonical: f64) -> Option<f64> {
    // Require the exact trailing base symbol to keep units such as `m` and `M` distinct.
    let prefix = symbol.strip_suffix(base)?;
    // Match the entire remainder to one prefix, including the empty spelling.
    let (_, prefix) = unit::SI_PREFIXES
        // Reuse the source table so aliases such as `u` and `µ` have identical scales.
        .iter()
        // Use equality so stacked or partial prefixes cannot match.
        .find(|(spelling, _)| *spelling == prefix)?;
    // Return model units per authored unit by dividing the two base-unit magnitudes.
    Some(prefix / canonical)
}
