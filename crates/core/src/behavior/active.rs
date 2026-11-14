//! Stage directed motion, growth, and division for eligible cells.
//!
//! Read the starting grids and the current cell volume to propose active
//! effects. The scheduler uses the same birth decision for capacity and commit.
//! Random movement and axis draws are deferred until the plan is accepted.

// Combine resolved population rules with the immutable observation snapshot.
use super::{DivisionRule, Rules};
// Read live cell volume and starting concentrations through the core types.
use crate::{Cell, ScalarField};

/// Lifecycle effects selected from one starting cell before the scheduler commits.
pub(crate) struct ActiveEffects {
    /// Maximum isotropic displacement in µm. The commit draws in survivor order.
    pub(crate) movement_um: f64,
    /// Capped volume in µm³ before any daughter volume is allocated.
    pub(crate) volume_um3: f64,
    /// Whether the post-growth volume triggers one birth.
    pub(crate) divide: bool,
    /// Optional division event settings carried to birth commit.
    pub(crate) division: Option<DivisionRule>,
    /// Observed gradient converted to a physical displacement in µm.
    pub(crate) directed_um: [f64; 3],
}

// Evaluate active mechanisms against the starting cell and grids.
impl Rules {
    /// Evaluate movement, growth, and division in that order against the starting
    /// volume. The scheduler calls this only for active survivors and uses the same
    /// proposed birth for capacity projection and commit.
    ///
    /// # Parameters
    /// - `self`: Ordered settings shared by a population.
    /// - `cell`: Starting cell whose volume drives growth, in µm³.
    /// - `fields`: Starting grids with all referenced slots active.
    /// - `max_volume`: Maximum nondividing sphere volume in µm³.
    ///
    /// # Returns
    /// Proposed motion, volume, and birth, with randomness deferred until commit.
    ///
    /// # Panics
    /// Panics if a chemotaxis rule references a missing or inactive field. The scheduler
    /// validates all dependencies before calling this method.
    pub(crate) fn active_effects(
        &self,
        cell: &Cell,
        fields: &[Option<ScalarField>],
        max_volume: f64,
    ) -> ActiveEffects {
        // Observe the gradient before any cell can exchange or move.
        let directed_um = self.chemotaxis.map_or([0.0; 3], |rule| {
            // Read the active grid checked before the scheduler started.
            let field = fields[rule.field_index]
                // Borrow the grid without changing concentrations for later observations.
                .as_ref()
                // The scheduler checked availability before staging any effects.
                .expect("available scalar field");
            // Use the gradient direction and avoid squaring potentially large slopes.
            let gradient = field.gradient(cell.position_um);
            // Scale before normalization to handle small and large finite gradients.
            let scale = gradient.iter().copied().map(f64::abs).fold(0.0, f64::max);
            // A flat or unrepresentable gradient contributes no displacement.
            if scale == 0.0 || !scale.is_finite() {
                // Avoid normalizing an undefined direction.
                return [0.0; 3];
            }
            // Normalize a vector with components bounded by one.
            let direction = nalgebra::Vector3::from(gradient.map(|component| component / scale));
            // Apply the configured distance independently of the slope magnitude.
            (direction.normalize() * rule.movement_um).into()
        });
        // Division compares the capped post-growth volume to the same threshold.
        let volume_um3 = (cell.volume_um3 + self.growth_um3_per_step)
            // Cap at the division threshold or at the largest sphere fitting the domain.
            .min(self.division_volume.unwrap_or(max_volume));
        // Emit one proposal so the capacity check and commit agree at exact equality.
        ActiveEffects {
            // Preserve RNG order by carrying the movement distance until commit.
            movement_um: self.movement_um,
            // Use volume as the authoritative size for growth and division.
            volume_um3,
            // Use the gradient observed at the starting position.
            directed_um,
            // Resolve birth placement from the shared population configuration.
            division: self.division,
            // Only populations configured to divide can propose births.
            divide: self
                // Keep the threshold in the same volume units as growth.
                .division_volume
                // Include exact equality so reaching the cap triggers a birth.
                .is_some_and(|limit| volume_um3 >= limit),
        }
    }
}
