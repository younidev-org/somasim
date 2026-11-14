//! Index occupied space for deterministic neighborhood candidate searches.
//!
//! Bucket centers using a width selected by the caller from the largest relevant reach.
//! Visit neighboring buckets in fixed offset order and visit entries in insertion order.
//! This limits pair search and gives interactions and mechanics predictable traversal.
//!
//! A candidate can lie outside the actual cutoff. The caller owns distance, radius, and
//! population eligibility because the spatial index is reused by distinct rules. An index
//! describes the positions supplied at construction, so a solver that moves cells during a
//! pass decides when to rebuild it.

// Resolve occupied bucket keys directly while ordered vectors govern traversal.
use std::collections::HashMap;

/// Index of cell centers at the start of a contact sweep or interaction pass.
pub(crate) struct SpatialGrid {
    /// Original cell slots grouped by occupied bucket and kept in insertion order.
    buckets: Vec<Vec<usize>>,
    /// Occupied neighboring bucket indices for each bucket, in fixed offset order.
    neighbors: Vec<Vec<usize>>,
    /// Reverse map from each original cell slot to its containing bucket.
    cell_buckets: Vec<usize>,
}

// Build and query an index for one snapshot of cell centers.
impl SpatialGrid {
    /// Index the supplied centers in traversal order. Choose a finite positive bucket width at
    /// least as large as the maximum query radius so every eligible neighbor lies in the same
    /// or an adjacent bucket.
    ///
    /// # Parameters
    /// - `positions`: Physical centers in [x, y, z] order, yielded in stable cell traversal
    ///   order.
    /// - `width`: Finite positive bucket width in the same units as positions, at least as
    ///   large as the maximum query radius.
    ///
    /// # Returns
    /// An index whose cell slots correspond to the order of the supplied centers.
    pub(crate) fn new(positions: impl Iterator<Item = [f64; 3]>, width: f64) -> Self {
        // Allocate lists only for occupied buckets.
        let mut buckets: Vec<Vec<usize>> = Vec::new();
        // Preserve key insertion order for building neighbor lists.
        let mut keys = Vec::new();
        // Hash lookup maps coordinates to buckets. The vectors control traversal
        // because hash iteration order would change which cells receive random draws.
        let mut by_key = HashMap::new();
        // Build a reverse lookup from cell slot to bucket index.
        let cell_buckets = positions
            // Use the caller’s cell order as the stable slot numbering.
            .enumerate()
            // Assign one center to its containing bucket.
            .map(|(index, position)| {
                // Floor coordinates so negative points fall into the correct half-open bucket.
                let key = position.map(|coordinate| (coordinate / width).floor() as i64);
                // Reuse the bucket index when another cell already occupies it.
                let bucket = *by_key.entry(key).or_insert_with(|| {
                    // Record the new key alongside its bucket in insertion order.
                    keys.push(key);
                    // Create the cell list only on the first visit to this key.
                    buckets.push(Vec::new());
                    // Store the slot of the newly appended bucket.
                    buckets.len() - 1
                });
                // Keep candidates in insertion order within each bucket.
                buckets[bucket].push(index);
                // Map this original cell slot back to the bucket it belongs to.
                bucket
            })
            // Collect the reverse lookup before constructing neighboring bucket lists.
            .collect();

        // A cell within one bucket width can only be in the same or an adjacent bucket.
        // Precompute neighboring occupied buckets once per bucket.
        let neighbors = keys
            // Consume the key vector in the same order as the bucket lists.
            .into_iter()
            // Build the neighborhood for one occupied bucket.
            .map(|[x, y, z]| {
                // Store indices only for neighbors that actually contain cells.
                let mut neighbors = Vec::new();
                // Include the current x plane and both adjacent planes.
                for dx in -1..=1 {
                    // Within each plane, visit the three possible y offsets.
                    for dy in -1..=1 {
                        // Use a fixed z offset order for repeatable traversal.
                        for dz in -1..=1 {
                            // Resolve the offset key without scanning or iterating the hash table.
                            if let Some(&bucket) = by_key.get(&[x + dx, y + dy, z + dz]) {
                                // Add the occupied bucket once in offset order.
                                neighbors.push(bucket);
                            }
                        }
                    }
                }
                // Return this bucket’s precomputed neighborhood.
                neighbors
            })
            // Align each neighborhood with its original bucket index.
            .collect();
        // Keep the indexed lists needed at query time.
        Self {
            // Retain each bucket’s ordered cell slots.
            buckets,
            // Retain the precomputed neighborhood for each bucket.
            neighbors,
            // Retain the reverse map for queries by original cell slot.
            cell_buckets,
        }
    }

    /// Visit the indexed slots in the query cell’s local buckets. Use a valid starting slot
    /// and apply the exact range test at the call site because the broad phase also returns
    /// the query cell and other possible false positives.
    ///
    /// # Parameters
    /// - `self`: Index built from the positions at the start of this pass.
    /// - `index`: Valid slot of the query cell in the indexed sequence.
    ///
    /// # Returns
    /// A borrowed iterator over candidate slots. Apply exact distance and self-exclusion
    /// checks at the call site.
    ///
    /// # Panics
    /// Panics if index is outside the indexed sequence.
    pub(crate) fn candidates(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        // Use the query slot to find its starting neighborhood.
        self.neighbors[self.cell_buckets[index]]
            // Traverse the neighborhood in the precomputed offset order.
            .iter()
            // Yield cell slots in bucket insertion order without allocating a candidate vector.
            .flat_map(|&bucket| self.buckets[bucket].iter().copied())
    }
}
