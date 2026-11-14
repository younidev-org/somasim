//! Configured cell rules and field-dependent outcomes.
//!
//! Resolve configuration once so the step loop can use indices and share
//! parameters across parents and daughters. Evaluation stages decisions
//! against the starting state for the scheduler to commit in order.

// Read core state and shared numerical helpers during behavior evaluation.
use super::{
    // Use population slots and starting centers from live cells.
    Cell,
    // Sample the unchanged concentration grid during fate evaluation.
    ScalarField,
    // Find nearby candidates before applying exact attack eligibility.
    environment::spatial::SpatialGrid,
    // Share center distances and spherical volume conventions with mechanics.
    state::agent::{displacement, sphere_volume},
};
// Draw attack outcomes from the scheduler’s trial random stream.
use rand::{RngExt, rngs::SmallRng};

/// Declaration-order population slot, shared by rules and cells for the entire run.
/// A distinct type prevents confusing population slots with agent or field indices.
// Copy and compare population slots without involving cell identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
// The private slot preserves declaration order and carries no range check.
pub struct PopulationId(usize);

// Keep conversions between raw indices and population slots explicit.
impl PopulationId {
    /// Wrap a population declaration index supplied by the caller. Build it from the same
    /// declaration list used to initialize the colony because the wrapper distinguishes
    /// namespaces but carries no bounds information.
    ///
    /// # Parameters
    /// - `index`: Zero-based slot in the population declaration list for this run.
    ///
    /// # Returns
    /// A typed population ID containing the original slot.
    pub fn from_index(index: usize) -> Self {
        // Keep the declaration slot unchanged while giving it a distinct Rust type.
        Self(index)
    }

    /// Recover the declaration slot for array access or export. Use the original population
    /// order because the slot represents a population for the life of the run.
    ///
    /// # Parameters
    /// - `self`: Population ID tied to the run’s declaration order.
    ///
    /// # Returns
    /// The zero-based slot for indexing rules or exporting the population.
    pub fn index(self) -> usize {
        // Recover the original slot for indexing or serialization.
        self.0
    }
}

/// Seed geometry and per-step rules shared by cells of one population.
///
/// The resolved population order supplies the indices used by cells and
/// interaction rules throughout a run.
pub struct Population {
    /// Number of founders seeded before the first simulation step.
    pub count: u32,
    /// Center of the founder distribution in physical x, y, z order, in µm.
    pub center_um: [f64; 3],
    /// Radius of the founder placement ball in µm. Zero gives a single proposed center.
    pub radius_um: f64,
    /// Founder diameter in µm, converted to volume during seeding.
    pub diameter_um: f64,
    /// Maximum random displacement in µm per step before wall constraints.
    pub movement_um: f64,
    /// Volume gained by each active cell per step, in µm³.
    pub growth_um3_per_step: f64,
    /// Optional diameter threshold in µm. The engine resolves it to a volume.
    pub divide_at_um: Option<f64>,
    /// Optional asymmetric division settings. Absence selects legacy equal division.
    pub division: Option<DivisionRule>,
    /// Optional directed movement against a resolved field slot.
    pub chemotaxis: Option<ChemotaxisRule>,
    /// Ordered exchange and response rules shared by cells of this population.
    pub field_rules: Vec<FieldRule>,
    /// Optional local attack rule for cells of this population.
    pub interaction: Option<InteractionRule>,
}

/// Immutable population settings for a spherical division event.
#[derive(Clone, Copy)]
pub struct DivisionRule {
    /// Daughter to parent volume ratio, dimensionless and strictly positive.
    pub daughter_to_parent_ratio: f64,
    /// Optional unit axis in physical x, y, z order, pointing toward the daughter.
    pub axis: Option<[f64; 3]>,
}

/// Immutable population settings for directed movement.
#[derive(Clone, Copy)]
pub struct ChemotaxisRule {
    /// Declaration-order slot of the field observed before exchange.
    pub field_index: usize,
    /// Directed movement distance in µm per step.
    pub movement_um: f64,
}

/// Per-step chance to kill each neighboring cell from the resolved target populations.
// Clone the active rule once when the colony takes ownership of its parameters.
#[derive(Clone)]
pub struct InteractionRule {
    /// Resolved population slots eligible to be attacked.
    pub target_populations: Vec<PopulationId>,
    /// Strict center-to-center attack cutoff in µm.
    pub radius_um: f64,
    /// Probability of killing an eligible target on one attempt during a step.
    pub kill_probability: f64,
}

/// Per-step exchanges and response thresholds for a resolved scalar field.
///
/// Exchange values are concentration changes in µM per step at the sampled
/// node. Thresholds use µM and apply to the concentration before exchange.
// Allow field observations to copy resolved numeric settings without allocation.
#[derive(Clone, Copy)]
pub struct FieldRule {
    /// Declaration-order slot of the field sampled and updated by this rule.
    pub field_index: usize,
    /// Requested uptake in µM per step, limited by concentration available at the node.
    pub consume_um_per_step: f64,
    /// Concentration added in µM per step after uptake.
    pub secrete_um_per_step: f64,
    /// Optional strict concentration threshold for arrest in µM.
    pub arrest_below_um: Option<f64>,
    /// Optional strict concentration threshold for field-induced death in µM.
    pub die_below_um: Option<f64>,
}

// Copy staged fates for capacity projection and compare them during commit.
#[derive(Clone, Copy, PartialEq)]
/// Per-step fate staged against the starting cell slot before lifecycle changes.
pub(super) enum CellState {
    /// Active cell eligible for movement, growth, and division.
    Growing,
    /// Survivor that exchanges with fields and skips active behavior for this step.
    Arrested,
    /// Field-induced death committed after the cell’s final exchange.
    Dead, // A field response allows the cell's final exchange.
    /// Interaction-induced death committed before field exchange.
    Killed, // A local interaction removes the cell before exchange.
}

// Evaluate field thresholds independently of mutation and removal.
impl FieldRule {
    /// Classify one field observation against its configured thresholds in micromolar. Strict
    /// comparisons allow equality, and death takes precedence over arrest for the same
    /// observation.
    ///
    /// # Parameters
    /// - `self`: Resolved rule containing the optional thresholds for one field.
    /// - `concentration`: Pre-exchange concentration at the cell’s center in µM.
    ///
    /// # Returns
    /// The staged fate for this observation. A lethal result takes priority over arrest.
    pub(super) fn response(self, concentration: f64) -> CellState {
        // Check the lethal threshold first so arrest cannot mask death.
        if self
            // A missing threshold disables death for this field.
            .die_below_um
            // Use a strict comparison so an exact threshold does not trigger death.
            .is_some_and(|threshold| concentration < threshold)
        {
            // Stage field death, which still permits exchange in the commit phase.
            CellState::Dead
        // Check for arrest only when this field does not cause death.
        } else if self
            // A missing threshold disables arrest for this field.
            .arrest_below_um
            // Use the same strict comparison as the death rule.
            .is_some_and(|threshold| concentration < threshold)
        {
            // Pause active behaviors while retaining the cell.
            CellState::Arrested
        } else {
            // Leave this observation neutral so another field can still change the fate.
            CellState::Growing
        }
    }
}

/// Lifecycle effects selected from one starting cell before the scheduler commits.
pub(super) struct ActiveEffects {
    /// Maximum isotropic displacement in µm. The commit draws in survivor order.
    pub(super) movement_um: f64,
    /// Capped volume in µm³ before any daughter volume is allocated.
    pub(super) volume_um3: f64,
    /// Whether the post-growth volume triggers one birth.
    pub(super) divide: bool,
    /// Optional division event settings carried to birth commit.
    pub(super) division: Option<DivisionRule>,
    /// Observed gradient converted to a physical displacement in µm.
    pub(super) directed_um: [f64; 3],
}

/// Declaration-order address of a scalar grid in a resolved population.
#[derive(Clone, Copy)]
pub(super) struct FieldId(pub(super) usize);

/// A field write requested at a cell’s starting center.
#[derive(Clone, Copy)]
pub(super) struct ExchangeEffect {
    /// Stable target slot in the world’s field array.
    pub(super) field: FieldId,
    /// Requested removal in µM at the sampled node.
    pub(super) uptake: f64,
    /// Addition in µM after uptake.
    pub(super) secretion: f64,
}

/// A resolved field behavior couples one observation with its exchange proposal.
pub(super) struct FieldBehavior {
    /// Ordered exchange emitted when the cell is eligible to write.
    pub(super) exchange: ExchangeEffect,
    /// Thresholds evaluated against the pre-exchange field.
    response: FieldRule,
}

/// Owned parameters shared by all cells in a resolved population.
pub(super) struct Rules {
    /// Maximum movement offset in µm for one active step.
    pub(super) movement_um: f64,
    /// Growth increment in µm³ for one active step.
    pub(super) per_step: f64,
    /// Optional division threshold in µm³, matching the unit used by growth.
    pub(super) division_volume: Option<f64>,
    /// Optional division event settings shared by ancestors and descendants.
    pub(super) division: Option<DivisionRule>,
    /// Optional directed movement shared across the population.
    pub(super) chemotaxis: Option<ChemotaxisRule>,
    /// Resolved field rules retained in declaration order for exchange.
    pub(super) field_rules: Vec<FieldBehavior>,
    /// Active attack rule, if its probability and target set permit an effect.
    pub(super) interaction: Option<InteractionRule>,
}

// Resolve founder configuration into the representation used during stepping.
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
    pub(super) fn active_effects(
        &self,
        cell: &Cell,
        fields: &[Option<ScalarField>],
        max_volume: f64,
    ) -> ActiveEffects {
        // Observe the gradient before any cell can exchange or move.
        let directed_um = self.chemotaxis.map_or([0.0; 3], |rule| {
            // Read the active grid checked before the scheduler started.
            let field = fields[rule.field_index]
                .as_ref()
                .expect("available scalar field");
            // Use the gradient direction and avoid squaring potentially large slopes.
            let gradient = field.gradient(cell.position_um);
            // Scale before normalization to handle small and large finite gradients.
            let scale = gradient.iter().copied().map(f64::abs).fold(0.0, f64::max);
            // A flat or unrepresentable gradient contributes no displacement.
            if scale == 0.0 || !scale.is_finite() {
                return [0.0; 3];
            }
            // Normalize a vector with components bounded by one.
            let direction = nalgebra::Vector3::from(gradient.map(|component| component / scale));
            // Apply the configured distance independently of the slope magnitude.
            (direction.normalize() * rule.movement_um).into()
        });
        // Division compares the capped post-growth volume to the same threshold.
        let volume_um3 =
            (cell.volume_um3 + self.per_step).min(self.division_volume.unwrap_or(max_volume));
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
                .division_volume
                .is_some_and(|limit| volume_um3 >= limit),
        }
    }

    /// Resolve the settings reused by all cells in one population. Convert the diameter
    /// threshold into volume once and drop inactive attacks so the scheduler can avoid
    /// unnecessary neighbor work.
    ///
    /// # Parameters
    /// - `population`: Validated founder settings and per-step rules for one declaration.
    ///
    /// # Returns
    /// Owned rules with the division threshold converted to µm³ and inactive attacks removed.
    pub(super) fn from_population(population: &Population) -> Self {
        // Keep resolved values together for every cell in this population.
        Self {
            // Movement already arrives as a per-step distance in micrometers.
            movement_um: population.movement_um,
            // The runtime has already scaled growth by the time step.
            per_step: population.growth_um3_per_step,
            // Compare against the same volume used for growth and daughter allocation.
            division_volume: population.divide_at_um.map(sphere_volume),
            // Preserve the configured event policy across generations.
            division: population.division,
            // Resolve the gradient rule once for all live cells of this population.
            chemotaxis: population.chemotaxis,
            // Own the resolved field rules after the input declarations go out of scope.
            field_rules: population
                .field_rules
                .iter()
                .map(|rule| FieldBehavior {
                    // Cache the typed target and per-step exchange for every cell sharing this rule.
                    exchange: ExchangeEffect {
                        // Keep the declaration slot stable even when unrelated fields are inactive.
                        field: FieldId(rule.field_index),
                        // Defer the availability clamp until ordered commit.
                        uptake: rule.consume_um_per_step,
                        // Keep secretion separate because earlier writes can feed later uptake.
                        secretion: rule.secrete_um_per_step,
                    },
                    // Copy the thresholds once during resolution.
                    response: *rule,
                })
                .collect(),
            // Retain only interactions that can change the world.
            interaction: population
                // An absent interaction means this population cannot attack.
                .interaction
                // Inspect the configuration without taking it from the model.
                .as_ref()
                // Avoid allocating neighbor work or consuming draws for disabled attacks.
                .filter(|rule| rule.kill_probability > 0.0 && !rule.target_populations.is_empty())
                // Own the active rule once per population.
                .cloned(),
        }
    }
}

/// Evaluate attacks against the starting colony and consume draws on the caller’s trial RNG.
/// Return marks indexed by original storage slot so all starting attackers can act before
/// removals change the array.
///
/// # Parameters
/// - `cells`: Live cells in their starting traversal order.
/// - `rules`: Resolved rules indexed by population ID.
/// - `rng`: Trial random stream advanced only for eligible attacks.
///
/// # Returns
/// A kill mask indexed by original cell slot, or an empty vector when no live attacker has
/// positive reach.
pub(super) fn killed_cells(cells: &[Cell], rules: &[Rules], rng: &mut SmallRng) -> Vec<bool> {
    // Size the index for the largest attack currently present.
    let max_radius = cells
        // Consider only live cells at the start of this pass.
        .iter()
        // Ignore populations whose cells have no active attack rule.
        .filter_map(|cell| rules[cell.population.index()].interaction.as_ref())
        // Use center-to-center reach in micrometers.
        .map(|rule| rule.radius_um)
        // Use zero as the sentinel for a pass without positive attack reach.
        .fold(0.0, f64::max);
    // Skip the spatial index when there can be no eligible attacks.
    if max_radius <= 0.0 {
        // Signal that there is no per-slot kill mask to apply.
        return Vec::new();
    }
    // Index starting positions so every attacker observes the same geometry.
    let grid = SpatialGrid::new(cells.iter().map(|cell| cell.position_um), max_radius);
    // Keep removals staged by original slot until all attacks finish.
    let mut killed = vec![false; cells.len()];
    // Traverse live cells in storage order to preserve seeded draw assignment.
    for (i, attacker) in cells.iter().enumerate() {
        // Use the attacker’s population to select the shared rule.
        let Some(rule) = &rules[attacker.population.index()].interaction else {
            // A cell without a rule consumes no attack draw.
            continue;
        };
        // Compare squared distances to avoid a square root per candidate.
        let radius_squared = rule.radius_um * rule.radius_um;
        // Inspect nearby buckets before applying exact biological eligibility.
        for j in grid.candidates(i) {
            // Resolve the candidate through the same starting slice used to build the index.
            let target = &cells[j];
            // Skip marked targets so a successful attack ends draws for that target.
            // Prevent a cell from attacking itself even if its own population is eligible.
            if j != i
                // Avoid drawing for a target whose removal is already staged.
                && !killed[j]
                // Apply the configured target populations before computing the exact range.
                && rule.target_populations.contains(&target.population)
                // Exclude a target exactly on the cutoff.
                && displacement(attacker, target).norm_squared() < radius_squared
                // Consume randomness only after every deterministic eligibility test passes.
                && rng.random::<f64>() < rule.kill_probability
            {
                // Stage the victim without changing which attackers can still act.
                killed[j] = true;
            }
        }
    }
    // Return the original-slot mask to the scheduler.
    killed
}

/// Stage cell fates against the same pre-exchange concentrations. Reuse starting-slot order to
/// apply each outcome to its source cell, and return an empty vector when both fields and kill
/// marks are absent so the scheduler can skip the pass.
///
/// # Parameters
/// - `cells`: Live cells before exchange, movement, or removal.
/// - `rules`: Resolved population rules indexed by population ID.
/// - `fields`: Starting concentrations in declaration order with every referenced slot
///   present and active.
/// - `killed`: Marks indexed by starting cell slot, or an empty slice when there were no
///   attacks.
///
/// # Returns
/// One fate per starting cell, or an empty vector when both field slots and kill marks are
/// absent.
pub(super) fn observe_fates(
    cells: &[Cell],
    rules: &[Rules],
    fields: &[Option<ScalarField>],
    killed: &[bool],
) -> Vec<CellState> {
    // Skip the observation pass when there are neither fields nor kill marks.
    if !fields.is_empty() || !killed.is_empty() {
        // Use the original live slice before compaction or movement.
        cells
            // Keep the observation phase read-only.
            .iter()
            // Align each observation with its original slot and kill mark.
            .enumerate()
            // Compute a single staged fate for this cell.
            .map(|(index, cell)| {
                // Treat an absent mask as no staged kill.
                if killed.get(index) == Some(&true) {
                    // Give local removal priority and skip field sensing for this victim.
                    return CellState::Killed;
                }
                // Start neutral and retain arrest if any field requests it.
                let mut state = CellState::Growing;
                // Read only the fields this population has configured.
                for rule in &rules[cell.population.index()].field_rules {
                    // Resolve the declaration slot before sampling.
                    let field = fields[rule.exchange.field.0]
                        // Borrow the grid so later cells see the same pre-exchange values.
                        .as_ref()
                        // Rely on the scheduler’s field-slot check before observation.
                        .expect("available scalar field");
                    // Evaluate the concentration at the starting center.
                    match rule.response.response(field.sample(cell.position_um)) {
                        // A lethal observation wins over any previous arrest.
                        CellState::Dead => return CellState::Dead,
                        // Retain arrest while checking other fields for death.
                        CellState::Arrested => state = CellState::Arrested,
                        // A neutral response leaves the accumulated fate alone.
                        _ => {}
                    }
                }
                // Return the strongest field response for this slot.
                state
            })
            // Materialize all fates before any exchange changes the grids.
            .collect()
    } else {
        // Let the scheduler bypass fate application for a world without observations.
        Vec::new()
    }
}
