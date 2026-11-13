//! Uniform buckets for finding nearby cells before applying exact distance tests.

use std::collections::HashMap;

/// Index of cell centers at the start of a contact sweep or interaction pass.
pub(super) struct SpatialGrid {
    buckets: Vec<Vec<usize>>,
    neighbors: Vec<Vec<usize>>,
    cell_buckets: Vec<usize>,
}

impl SpatialGrid {
    pub(super) fn new(positions: impl Iterator<Item = [f64; 3]>, width: f64) -> Self {
        let mut buckets: Vec<Vec<usize>> = Vec::new();
        let mut keys = Vec::new();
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

    /// Return candidates in bucket-offset and insertion order so seeded
    /// interaction draws do not depend on hash-map iteration order.
    pub(super) fn candidates(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        self.neighbors[self.cell_buckets[index]]
            .iter()
            .flat_map(|&bucket| self.buckets[bucket].iter().copied())
    }
}
