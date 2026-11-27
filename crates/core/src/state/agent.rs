//! Store live cells and track stable identities across births and removals.
//!
//! Use a contiguous cell vector for ordered traversal and a separate ID-to-slot map for
//! lookup. Compaction changes slots while surviving IDs stay the same. Updating the map at
//! lifecycle boundaries lets observers track agents independently of the storage position
//! the scheduler uses.
//!
//! The cell stores volume as the authoritative size for growth and division. Contact and
//! exporters derive diameter through the shared spherical conversion. Population identity
//! links the live state to the rules it shares with other members and descendants.

// Link each cell to the shared rule slot for its population.
use crate::PopulationId;
// Share spherical conversions with the lifecycle and mechanics phases.
use crate::math::sphere_diameter;
// Resolve stable IDs independently of the ordered vector used by the scheduler.
use std::collections::HashMap;

/// Live agent state with an identity independent of its storage slot.
///
/// A cell ID survives growth and identifies the retained parent after division.
/// Volume is the state used for growth and division. Geometry and export
/// derive diameter from it so both use the same size.
#[derive(Clone)]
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
    /// - `self`: Cell whose stored volume is measured in µm³.
    ///
    /// # Returns
    /// The equivalent spherical diameter in µm.
    pub fn diameter_um(&self) -> f64 {
        // Invert the spherical volume formula so growth and geometry share one size.
        sphere_diameter(self.volume_um3)
    }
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
    /// - `self`: Storage with its lookup maintained by lifecycle commits.
    /// - `id`: Run-local stable cell ID.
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
    /// - `self`: Live storage receiving the batch.
    /// - `cells`: Cells with unique, newly allocated IDs in commit order.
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

    /// Replace a complete generation after authored planning succeeds. Reuse the
    /// vector and lookup allocations while preserving the accepted traversal order.
    ///
    /// # Parameters
    /// - `self`: Live storage at the publication boundary.
    /// - `next_id`: Next unused stable identity from the accepted generation.
    /// - `cells`: Accepted cells in traversal order, with unique IDs.
    ///
    /// # Returns
    /// Publishes the new generation, its ID index, and the updated ID allocator.
    pub(crate) fn replace_generation(
        &mut self,
        next_id: u64,
        cells: impl IntoIterator<Item = Cell>,
    ) {
        // Remove the old geometry and lookup entries before assigning new slots.
        self.cells.clear();
        self.slots_by_id.clear();
        // Reuse the shared slot update so each appended cell can be found by ID.
        self.append(cells);
        // Keep identity allocation independent of slots populated by the iterator.
        self.next_id = next_id;
    }

    /// Apply one lifecycle commit in original storage order. Refresh the lookup only if
    /// cells were removed, because stable compaction can shift the surviving slots.
    ///
    /// # Parameters
    /// - `self`: Starting live storage.
    /// - `keep`: Commit callback that can update a cell and returns whether it survives.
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
