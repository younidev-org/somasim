//! Ordered live-agent storage, stable identity, and spherical geometry.
//!
//! Geometry operations use stack-allocated nalgebra vectors. Public cell
//! coordinates remain arrays so the runtime can consume them directly.

// Link each cell to the shared rule slot for its population.
use crate::PopulationId;
// Use fixed-size vectors for internal displacement and direction calculations.
use nalgebra::Vector3;
// Draw proposal coordinates from the run’s seeded stream.
use rand::{RngExt, rngs::SmallRng};
// Resolve stable IDs independently of the ordered vector used by the scheduler.
use std::collections::HashMap;
// Use the same spherical conversion constant for volume and diameter.
use std::f64::consts::PI;

/// Live agent state with an identity independent of its storage slot.
///
/// A cell ID survives growth and identifies the retained parent after division.
/// Volume is the state used for growth and equal division. Geometry and export
/// derive diameter from it so both use the same size.
pub struct Cell {
    /// Run-local cell identity retained across movement, growth, and parent division.
    pub id: u64,
    /// Cell center in physical x, y, z order, in µm.
    pub position_um: [f64; 3],
    /// Stable rule slot inherited by the cell’s descendants.
    pub population: PopulationId,
    /// Whether the cell currently skips active movement, growth, and division.
    pub arrested: bool,
    /// Authoritative size in µm³ used to conserve volume at division.
    pub(crate) volume_um3: f64,
}

// Derive observable geometry from the stored volume.
impl Cell {
    /// Derive the current spherical diameter in micrometers from the cell’s volume. Read it
    /// for contact or export so growth and division have a single authoritative size.
    ///
    /// # Parameters
    /// - `self` — Cell whose stored volume is measured in µm³.
    ///
    /// # Returns
    /// The equivalent spherical diameter in µm.
    pub fn diameter_um(&self) -> f64 {
        // Invert the spherical volume formula so growth and geometry share one size.
        (self.volume_um3 / (PI / 6.0)).cbrt()
    }
}

/// Convert a diameter in micrometers into cubic micrometers. Share this formula between
/// initialization and threshold resolution so growth and division compare the same quantity.
///
/// # Parameters
/// - `diameter` — Nonnegative spherical diameter in µm.
///
/// # Returns
/// The corresponding volume in µm³.
pub(crate) fn sphere_volume(diameter: f64) -> f64 {
    // Use diameter directly so thresholds and founder sizes take the same conversion path.
    (PI / 6.0) * diameter.powi(3)
}

/// Keep cells contiguous for ordered sweeps and resolve stable IDs through a separate map.
/// Lifecycle commits maintain the map without using its iteration order for any phase.
pub(crate) struct Agents {
    /// Ordered live cells used for deterministic traversal and snapshot construction.
    pub(crate) cells: Vec<Cell>,
    /// Live IDs mapped to current vector slots. Storage compaction can change these slots.
    slots_by_id: HashMap<u64, usize>,
    /// Next unused identity, independent of slots freed by removals.
    pub(crate) next_id: u64,
}

// Initialize ordered live storage before the first founder is seeded.
impl Agents {
    /// Start empty ordered storage with the first agent ID reserved for the first founder.
    /// Give each run its own storage so IDs are stable within a run and deterministic replay
    /// starts from the same sequence.
    ///
    /// # Returns
    /// Empty live-cell storage with next agent ID set to one.
    pub(crate) fn new() -> Self {
        // Initialize only the state that persists between steps.
        Self {
            // Keep live cells contiguous and preserve their insertion order.
            cells: Vec::new(),
            // Only live agents need entries, even in runs with many past births.
            slots_by_id: HashMap::new(),
            // Start the run’s ID sequence at one, independent of storage slots.
            next_id: 1,
        }
    }

    /// Resolve an ID against committed storage. Use this for identity-based observation.
    ///
    /// # Parameters
    /// - `self` — Storage with its lookup maintained by lifecycle commits.
    /// - `id` — Run-local stable cell ID.
    ///
    /// # Returns
    /// The live cell, or `None` for an unknown or removed ID.
    pub(crate) fn cell(&self, id: u64) -> Option<&Cell> {
        // Read the current slot without depending on hash iteration order.
        let &slot = self.slots_by_id.get(&id)?;
        // Borrow the same cell used by ordered traversal and snapshots.
        self.cells.get(slot)
    }

    /// Append committed cells in the supplied order. Use for founders and staged births
    /// after assigning each cell a fresh ID.
    ///
    /// # Parameters
    /// - `self` — Live storage receiving the batch.
    /// - `cells` — Cells with unique, newly allocated IDs in commit order.
    ///
    /// # Returns
    /// Updates storage and makes the appended IDs available for lookup.
    pub(crate) fn append(&mut self, cells: impl IntoIterator<Item = Cell>) {
        // Visit births in staging order to preserve later traversal.
        for cell in cells {
            // Appending leaves all existing slots valid.
            self.slots_by_id.insert(cell.id, self.cells.len());
            // Publish the cell at the slot just assigned to its ID.
            self.cells.push(cell);
        }
    }

    /// Apply one lifecycle commit in original storage order. Refresh the lookup only if
    /// cells were removed, because stable compaction can shift the surviving slots.
    ///
    /// # Parameters
    /// - `self` — Starting live storage.
    /// - `keep` — Commit callback that can update a cell and returns whether it survives.
    ///   The callback must preserve the cell ID.
    ///
    /// # Returns
    /// Compacts storage and removes stale IDs before the next phase.
    pub(crate) fn retain(&mut self, keep: impl FnMut(&mut Cell) -> bool) {
        // Remember the count so a step without deaths can skip reindexing.
        let before = self.cells.len();
        // Commit each fate once and preserve the original order of survivors.
        self.cells.retain_mut(keep);
        // A shorter vector means old slots can no longer be trusted.
        if self.cells.len() != before {
            // Drop stale IDs while reusing the map allocation.
            self.slots_by_id.clear();
            // Rebuild from surviving cells, which define the new slots.
            self.slots_by_id.extend(
                // Read live cells in their compacted order.
                self.cells
                    // Borrow each cell to recover its stable ID.
                    .iter()
                    // Enumerate the new slots after compaction.
                    .enumerate()
                    // Index the stable ID by its current slot.
                    .map(|(slot, cell)| (cell.id, slot)),
            );
        }
    }
}

/// Return the vector from the first center to the second in micrometers. Contact uses this
/// orientation to move the pair in opposite directions, and interactions use its length to
/// check range.
///
/// # Parameters
/// - `from` — Cell whose center is the vector origin.
/// - `to` — Cell whose center is the vector endpoint.
///
/// # Returns
/// The vector from the first center to the second in µm.
pub(crate) fn displacement(from: &Cell, to: &Cell) -> Vector3<f64> {
    // Subtract in target-minus-source order so a positive correction points toward the target.
    Vector3::from(to.position_um) - Vector3::from(from.position_um)
}

/// Draw a uniform point from the unit ball by rejecting cube samples outside it. Preserve x,
/// y, z draw order so seeding and movement reproduce the same samples for the same random
/// state.
///
/// # Parameters
/// - `rng` — Mutable run stream consumed in x, y, z order for each proposal.
///
/// # Returns
/// A dimensionless vector distributed uniformly in the unit ball.
pub(crate) fn sample_ball(rng: &mut SmallRng) -> Vector3<f64> {
    // Repeat until a sample belongs to the unit ball.
    loop {
        // Use a cube as the proposal distribution before rejecting its corners.
        let vector = Vector3::new(
            // Draw x first to keep the seeded stream reproducible.
            rng.random_range(-1.0..1.0),
            // Draw y independently so the proposal is uniform across the cube.
            rng.random_range(-1.0..1.0),
            // Draw z last before testing the whole point.
            rng.random_range(-1.0..1.0),
        );
        // Accept the entire ball, including its surface.
        if vector.norm() <= 1.0 {
            // Keep the sampled radius because movement magnitude varies as well as direction.
            return vector;
        }
    }
}

/// Return a unit direction for division or a degenerate contact. Reject near-zero samples
/// before normalization so a coincident pair still gets a valid direction.
///
/// # Parameters
/// - `rng` — Mutable run stream used to sample a nondegenerate vector.
///
/// # Returns
/// A dimensionless unit vector with no preferred orientation.
pub(crate) fn sample_direction(rng: &mut SmallRng) -> Vector3<f64> {
    // Retry when the sampled vector is too small to normalize.
    loop {
        // Start from an isotropic distribution so the axis has no preferred direction.
        let vector = sample_ball(rng);
        // Use the same Euclidean length as the contact solver.
        let length = vector.norm();
        // Keep the divisor safely above zero.
        if length > 1e-12 {
            // Remove magnitude so the caller controls the physical displacement.
            return vector / length;
        }
    }
}
