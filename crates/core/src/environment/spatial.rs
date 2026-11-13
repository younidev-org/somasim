//! Uniform buckets limit the candidate search to occupied nearby space.
//! The caller chooses the maximum search range as the bucket width and
//! applies the exact distance test for its rule.

use std::collections::HashMap;

/// Index of cell centers at the start of a contact sweep or interaction pass.
pub(crate) struct SpatialGrid {
    buckets: Vec<Vec<usize>>,
    neighbors: Vec<Vec<usize>>,
    cell_buckets: Vec<usize>,
}

impl SpatialGrid {
    pub(crate) fn new(positions: impl Iterator<Item = [f64; 3]>, width: f64) -> Self {
        let mut buckets: Vec<Vec<usize>> = Vec::new();
        let mut keys = Vec::new();
        // Hash lookup maps coordinates to buckets. The vectors control traversal
        // because hash iteration order would change which cells receive random draws.
        let mut by_key = HashMap::new();
        let cell_buckets = positions
            .enumerate()
            .map(|(index, position)| {
                let key = position.map(|coordinate| (coordinate / width).floor() as i64);
                let bucket = *by_key.entry(key).or_insert_with(|| {
                    keys.push(key);
                    buckets.push(Vec::new());
                    buckets.len() - 1
                });
                buckets[bucket].push(index);
                bucket
            })
            .collect();

        // A cell within one bucket width can only be in the same or an adjacent bucket.
        let neighbors = keys
            .into_iter()
            .map(|[x, y, z]| {
                let mut neighbors = Vec::new();
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        for dz in -1..=1 {
                            if let Some(&bucket) = by_key.get(&[x + dx, y + dy, z + dz]) {
                                neighbors.push(bucket);
                            }
                        }
                    }
                }
                neighbors
            })
            .collect();
        Self {
            buckets,
            neighbors,
            cell_buckets,
        }
    }

    /// Candidates come from the starting positions and may include the query cell.
    pub(crate) fn candidates(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        self.neighbors[self.cell_buckets[index]]
            .iter()
            .flat_map(|&bucket| self.buckets[bucket].iter().copied())
    }
}
