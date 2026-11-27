//! Check snapshot geometry and bitwise equivalence independently of cell rules.

use super::*;
use crate::{PopulationId, math::sphere_volume};
use rand::SeedableRng;

/// Build equal-radius cells, including coincident pairs, for contact-only tests.
///
/// # Parameters
/// - `id`: Unique stable ID.
/// - `center`: Initial position in µm.
///
/// # Returns
/// A 2 µm sphere with no active motion.
fn sphere(id: u64, center: [f64; 3]) -> Cell {
    Cell {
        id,
        population: PopulationId::from_index(0),
        position_um: center,
        volume_um3: sphere_volume(2.0),
        arrested: false,
    }
}

/// An isolated pair separates by the overlap. A sphere touching a wall stays inside it.
#[test]
fn separates_pairs_and_respects_full_sphere_walls() {
    let rng = SmallRng::seed_from_u64(42);
    let mut cells = [sphere(1, [-0.5, 0., 0.]), sphere(2, [0.5, 0., 0.])];
    relax_snapshot(&mut cells, [-8., 8.], &rng, None);
    assert_eq!(cells.map(|cell| cell.position_um[0]), [-1.0, 1.0]);

    let mut wall = [sphere(1, [-7., 0., 0.]), sphere(2, [-6.5, 0., 0.])];
    relax_snapshot(&mut wall, [-8., 8.], &rng, None);
    assert_eq!(wall[0].position_um[0], -7.0);
    assert!(wall[1].position_um[0] > -5.02);
}

/// The old centers, ordered neighbor sums, and degenerate directions are worker-independent.
#[test]
fn independent_updates_match_inline_for_dense_coincident_geometry() {
    let sample: Vec<_> = (0..144)
        .map(|id| sphere(id, [(id / 2 % 6) as f64, (id / 12 % 6) as f64, 0.]))
        .collect();
    let rng = SmallRng::seed_from_u64(13);
    let mut reference = sample.clone();
    relax_snapshot(&mut reference, [-10., 10.], &rng, None);
    for workers in [2, 4] {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(workers)
            .build()
            .unwrap();
        let mut actual = sample.clone();
        relax_snapshot(&mut actual, [-10., 10.], &rng, Some(&pool));
        assert!(reference.iter().zip(actual).all(|(reference, actual)| {
            reference.position_um.map(f64::to_bits) == actual.position_um.map(f64::to_bits)
        }));
    }
}
