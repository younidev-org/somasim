//! Declare the biological configuration supplied to the core.
//!
//! Population inputs describe founder geometry and rules in physical or
//! per-step units. A stable population slot links founders and descendants to
//! the rules resolved at initialization, keeping configuration out of live cells.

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
