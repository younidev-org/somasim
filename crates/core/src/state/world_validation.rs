//! Check the resolved dependencies and numerical settings of a world before seeding.
//!
//! Verify domain and step settings, grid geometry, and the optional force solver. Then check
//! each population in declaration order, including its placement, lifecycle, motion, field
//! references, and attack targets. Diagnostics identify the invalid setting or declaration
//! slot.
//!
//! These checks protect callers of the numerical engine, whose inputs can come from
//! different adapters. Running them before construction avoids consuming founder draws or
//! allocating live cells for an inconsistent configuration. The scheduler retains its step-
//! time checks for field slots and live-cell capacity.

// Report invalid inputs before seeding consumes any random draws.
use crate::diagnostic::DiagnosticCode;
use crate::{
    Population, ScalarField, SphericalMechanics,
    limits::{
        MAX_DIVISION_RATIO, MAX_DOMAIN_COORDINATE_UM, MAX_FORCE_COEFFICIENT,
        MAX_INTERACTION_MARGIN_UM, MIN_CELL_DIAMETER_UM, MIN_DIVISION_RATIO,
        MIN_INTERACTION_RADIUS_UM,
    },
};
use anyhow::{Result, ensure};

/// Validate domain geometry and the physical time step.
///
/// # Parameters
/// - `bounds_um`: Cubic bounds in µm.
/// - `time_step_min`: Physical step interval in minutes.
///
/// # Returns
/// Success when these resolved inputs are valid.
///
/// # Errors
/// Returns a diagnostic for invalid inputs.
pub(super) fn validate_geometry(bounds_um: [f64; 2], time_step_min: f64) -> Result<()> {
    // Bound geometry before evaluating sphere volumes or seeding positions.
    let [min, max] = bounds_um;
    // Use the same coordinate envelope as the source validator.
    ensure!(
        min >= -f64::from(MAX_DOMAIN_COORDINATE_UM)
            && max <= f64::from(MAX_DOMAIN_COORDINATE_UM)
            && min < max,
        DiagnosticCode::InvalidDomain.error("invalid world bounds")
    );
    // All scaled rates and mechanics share the caller's positive physical interval.
    ensure!(
        time_step_min.is_finite() && time_step_min >= f64::MIN_POSITIVE,
        DiagnosticCode::InvalidTimeStep.error("invalid world time step")
    );
    // Permit construction after these checks pass.
    Ok(())
}

/// Validate grid geometry against the common cell domain.
///
/// # Parameters
/// - `fields`: Ordered field slots.
/// - `[min, max]`: Cubic bounds in µm.
///
/// # Returns
/// Success when these resolved inputs are valid.
///
/// # Errors
/// Returns a diagnostic for invalid inputs.
pub(super) fn validate_fields(fields: &[Option<ScalarField>], [min, max]: [f64; 2]) -> Result<()> {
    // Compare each grid against the same geometry used by cell positions.
    for field in fields.iter().flatten() {
        // Read exported spacing directly to avoid reconstructing bounds through rounding.
        let (origin, spacing, resolution) = field.geometry();
        // Use the same spacing expression as field initialization.
        ensure!(
            origin == min && spacing == (max - min) / (resolution - 1) as f64,
            DiagnosticCode::InvalidGridGeometry.error("field geometry differs from world bounds")
        );
    }
    // Permit construction after these checks pass.
    Ok(())
}

/// Check optional spherical-force settings before integration.
///
/// # Parameters
/// - `mechanics`: Optional solver settings.
/// - `time_step_min`: Physical step interval in minutes.
///
/// # Returns
/// Success when these resolved inputs are valid.
///
/// # Errors
/// Returns a diagnostic for invalid inputs.
pub(super) fn validate_mechanics(
    mechanics: Option<SphericalMechanics>,
    time_step_min: f64,
) -> Result<()> {
    // Check the optional solver before any agent draws or allocation.
    if let Some(settings) = mechanics {
        // Match the source validator's limits on the force and integration terms.
        ensure!(
            settings.time_step_min == time_step_min
                && (0.0..=f64::MAX).contains(&settings.adherence)
                && (f64::MIN_POSITIVE..=f64::MAX).contains(&settings.max_displacement_um)
                && (0.0..=MAX_INTERACTION_MARGIN_UM).contains(&settings.interaction_margin_um)
                && (0.0..=MAX_FORCE_COEFFICIENT).contains(&settings.repulsion)
                && (0.0..=MAX_FORCE_COEFFICIENT).contains(&settings.attraction),
            DiagnosticCode::InvalidMechanics.error("invalid spherical mechanics settings")
        );
    }
    // Permit construction after these checks pass.
    Ok(())
}

/// Check seed geometry and growth bounds.
///
/// # Parameters
/// - `index`: Population declaration slot.
/// - `population`: Resolved population settings.
/// - `[min, max]`: Cubic bounds in µm.
///
/// # Returns
/// Success when these resolved inputs are valid.
///
/// # Errors
/// Returns a diagnostic for invalid inputs.
fn validate_shape(index: usize, population: &Population, [min, max]: [f64; 2]) -> Result<()> {
    // Lengths must fit the cube and growth must be representable per step.
    let width = max - min;
    // Inclusive ranges reject nonfinite inputs as well as bad magnitudes.
    ensure!(
        (MIN_CELL_DIAMETER_UM..=width).contains(&population.diameter_um)
            && (0.0..=width).contains(&population.radius_um)
            && (0.0..=width).contains(&population.movement_um)
            && (0.0..=f64::MAX).contains(&population.growth_um3_per_step)
            // An optional division diameter must fit and never precede founder size.
            && population
                .divide_at_um
                .is_none_or(|v| (population.diameter_um..=width).contains(&v))
            // Check the entire seed ball against both faces of every axis.
            && population
                .center_um
                .iter()
                .all(|&x| x - population.radius_um >= min && x + population.radius_um <= max),
        DiagnosticCode::InvalidPopulation.error(format_args!(
            "invalid geometry or lifecycle settings for population {index}"
        ))
    );
    // Permit construction after these checks pass.
    Ok(())
}

/// Validate a resolved division event.
///
/// # Parameters
/// - `index`: Population declaration slot.
/// - `population`: Resolved population settings.
///
/// # Returns
/// Success when these resolved inputs are valid.
///
/// # Errors
/// Returns a diagnostic for invalid inputs.
fn validate_division(index: usize, population: &Population) -> Result<()> {
    // Verify explicit division settings before any cell can stage a birth.
    if let Some(rule) = population.division {
        // The resolved axis is unit length and the ratio preserves positive volumes.
        ensure!(
            population.divide_at_um.is_some()
                // Keep both resulting volume fractions representable.
                && (MIN_DIVISION_RATIO..=MAX_DIVISION_RATIO)
                    .contains(&rule.daughter_to_parent_ratio)
                // An omitted axis is sampled only when a division commits.
                && rule.axis.is_none_or(|axis| {
                    // Check normalization within floating-point rounding error.
                    (axis.iter().map(|v| v * v).sum::<f64>() - 1.0).abs() <= 1e-12
                }),
            DiagnosticCode::InvalidDivision.error(format_args!(
                "invalid division settings for population {index}"
            ))
        );
    }
    // Permit construction after these checks pass.
    Ok(())
}

/// Validate the gradient rule and its field dependency.
///
/// # Parameters
/// - `index`: Population declaration slot.
/// - `population`: Resolved population settings.
/// - `fields`: Ordered field slots.
/// - `width`: Domain width in µm.
///
/// # Returns
/// Success when these resolved inputs are valid.
///
/// # Errors
/// Returns a diagnostic for invalid inputs.
fn validate_chemotaxis(
    index: usize,
    population: &Population,
    fields: &[Option<ScalarField>],
    width: f64,
) -> Result<()> {
    // Check the directed speed and the grid it will observe before exchange.
    if let Some(rule) = population.chemotaxis {
        // Inactive slots cannot satisfy a gradient dependency.
        ensure!(
            (0.0..=width).contains(&rule.movement_um)
                && fields.get(rule.field_index).is_some_and(Option::is_some),
            DiagnosticCode::InvalidChemotaxis.error(format_args!(
                "invalid chemotaxis settings for population {index}"
            ))
        );
    }
    // Permit construction after these checks pass.
    Ok(())
}

/// Validate attack reach, probability, and targets.
///
/// # Parameters
/// - `index`: Population declaration slot.
/// - `population`: Resolved population settings.
/// - `population_count`: Number of declared populations.
/// - `width`: Domain width in µm.
///
/// # Returns
/// Success when these resolved inputs are valid.
///
/// # Errors
/// Returns a diagnostic for invalid inputs.
fn validate_interaction(
    index: usize,
    population: &Population,
    population_count: usize,
    width: f64,
) -> Result<()> {
    // Validate attack settings before the scheduler can query neighbors.
    if let Some(rule) = &population.interaction {
        // Target slots refer to this same declaration list.
        ensure!(
            (MIN_INTERACTION_RADIUS_UM..=width).contains(&rule.radius_um)
                && (0.0..=1.0).contains(&rule.kill_probability)
                && rule
                    .target_populations
                    .iter()
                    .all(|id| id.index() < population_count),
            DiagnosticCode::InvalidInteraction
                .error(format_args!("invalid interaction for population {index}"))
        );
    }
    // Permit construction after these checks pass.
    Ok(())
}

/// Validate exchange rates, thresholds, and grid dependencies.
///
/// # Parameters
/// - `index`: Population declaration slot.
/// - `population`: Resolved population settings.
/// - `fields`: Ordered field slots.
///
/// # Returns
/// Success when these resolved inputs are valid.
///
/// # Errors
/// Returns a diagnostic for invalid inputs.
fn validate_exchange(
    index: usize,
    population: &Population,
    fields: &[Option<ScalarField>],
) -> Result<()> {
    // Validate dependencies and per-step scalar values before any state is seeded.
    for rule in &population.field_rules {
        // Inactive slots retain their ID but cannot fulfill a field dependency.
        ensure!(
            fields.get(rule.field_index).is_some_and(Option::is_some),
            DiagnosticCode::UnavailableField.error(format_args!(
                "population {index} references unavailable scalar field {}",
                rule.field_index
            ))
        );
        // Preserve optional thresholds and enforce nonnegative physical concentrations.
        ensure!(
            [
                // Uptake and secretion are always present in the resolved rule.
                Some(rule.consume_um_per_step),
                Some(rule.secrete_um_per_step),
                // Thresholds can be absent when this rule only exchanges.
                rule.arrest_below_um,
                rule.die_below_um
            ]
            .into_iter()
            // Skip disabled thresholds while checking every configured quantity.
            .flatten()
            .all(|value| (0.0..=f64::MAX).contains(&value)),
            DiagnosticCode::InvalidFieldRule.error(format_args!(
                "invalid scalar field rule for population {index}"
            ))
        );
    }
    // Permit construction after these checks pass.
    Ok(())
}

/// Validate population declarations in order so diagnostics identify the originating slot.
///
/// # Parameters
/// - `populations`: Resolved populations in declaration order.
/// - `fields`: Ordered field slots.
/// - `bounds_um`: Cubic bounds in µm.
///
/// # Returns
/// Success when these resolved inputs are valid.
///
/// # Errors
/// Returns a diagnostic for invalid inputs.
pub(super) fn validate_populations(
    populations: &[Population],
    fields: &[Option<ScalarField>],
    bounds_um: [f64; 2],
) -> Result<()> {
    // Even populations without founders must have valid shared rules.
    for (index, population) in populations.iter().enumerate() {
        // Keep the original diagnostic precedence within each population.
        validate_shape(index, population, bounds_um)?;
        validate_division(index, population)?;
        validate_chemotaxis(index, population, fields, bounds_um[1] - bounds_um[0])?;
        validate_interaction(
            index,
            population,
            populations.len(),
            bounds_um[1] - bounds_um[0],
        )?;
        validate_exchange(index, population, fields)?;
    }
    // Permit construction after these checks pass.
    Ok(())
}
