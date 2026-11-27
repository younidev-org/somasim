//! Check spherical force calculations and contact updates on controlled geometries.
//!
//! Use isolated pairs, brute-force comparisons, and larger cell arrangements to verify force
//! magnitude, candidate coverage, integration limits, and wall confinement. Known
//! configurations make it possible to distinguish a force-law error from an error in
//! traversal or displacement.
//!
//! These tests check private numerical operations directly. Seeded world and release fixture
//! checks separately exercise mechanics in the presence of lifecycle changes and field
//! transport.

use super::*;
use rand::SeedableRng;

/// Supply the pinned coefficients explicitly so changes to the shipped preset
/// cannot also change the independent force-law test reference.
///
/// # Returns
/// Fixed settings for isolated BioDynaMo comparisons.
fn pinned_settings() -> SphericalMechanics {
    // Match the published pair law and use a positive integration cap.
    SphericalMechanics {
        interaction_margin_um: 1.5,
        repulsion: 2.0,
        attraction: 1.0,
        time_step_min: 1.0,
        adherence: 0.0,
        max_displacement_um: 1.0,
    }
}

/// Check the two mixed-radius vectors from the pinned BioDynaMo GeneralSphere fixture.
#[test]
fn pair_force_matches_pinned_general_sphere() {
    let mut rng = SmallRng::seed_from_u64(42);
    for (neighbor, radius, expected) in [
        (
            [0.0; 3],
            2.5,
            [7.142918406724114, 6.493562187931012, 5.844205969137911],
        ),
        (
            [5.0, 5.0, 0.0],
            5.0,
            [-5.745465883172018, -5.892785521202069, 1.3258767422704656],
        ),
    ] {
        let delta = Vector3::new(1.1, 1.0, 0.9) - Vector3::from(neighbor);
        let force = pair_force(delta, 4.0, radius, pinned_settings(), &mut rng);
        assert!((force - Vector3::from(expected)).norm() < 1e-12);
    }
}

/// Isolate the sign change and cutoff with equal spheres and a single coordinate axis.
#[test]
fn pair_force_repels_attracts_and_vanishes_at_cutoff() {
    let mut rng = SmallRng::seed_from_u64(42);
    for (distance, magnitude) in [
        (10.0, 2.0 - 2.75_f64.sqrt()),
        (10.75, 0.5 - (2.75_f64 * 0.25).sqrt()),
        (11.0, 0.0),
        (11.01, 0.0),
    ] {
        let delta = Vector3::new(distance, 0.0, 0.0);
        let force = pair_force(delta, 4.0, 4.0, pinned_settings(), &mut rng);
        assert!((force - Vector3::new(magnitude, 0.0, 0.0)).norm() < 1e-12);
        assert_eq!(
            force,
            -pair_force(-delta, 4.0, 4.0, pinned_settings(), &mut rng)
        );
    }
}

/// Isolate custom coefficients at a distance where both terms contribute.
///
/// # Panics
/// Panics if either coefficient is ignored or applied to the wrong term.
#[test]
fn pair_force_uses_resolved_repulsion_and_attraction() {
    // Unit overlap and reduced radius 2.75 make both terms easy to check.
    let settings = SphericalMechanics {
        repulsion: 4.0,
        attraction: 0.5,
        ..pinned_settings()
    };
    let mut rng = SmallRng::seed_from_u64(42);
    let force = pair_force(Vector3::new(10.0, 0.0, 0.0), 4.0, 4.0, settings, &mut rng);
    let expected = Vector3::new(4.0 - 0.5 * 2.75_f64.sqrt(), 0.0, 0.0);
    assert!((force - expected).norm() < 1e-12);
}

/// Verify the near-coincident branch reproduces its bounded draw on the same seed.
#[test]
fn coincident_force_is_seeded_and_bounded() {
    let force = |seed| {
        pair_force(
            Vector3::zeros(),
            4.0,
            2.5,
            pinned_settings(),
            &mut SmallRng::seed_from_u64(seed),
        )
    };
    let first = force(42);
    assert_eq!(first, force(42));
    assert_ne!(first, force(43));
    assert!(
        first
            .iter()
            .all(|component| (-3.0..=3.0).contains(component))
    );
}

/// Compare the indexed accumulation with exhaustive pairs using an independent scalar law.
#[test]
fn indexed_forces_match_all_pairs_for_mixed_radii() {
    use crate::{Colony, Population};

    let mut rng = SmallRng::seed_from_u64(7);
    let populations: Vec<_> = (0..64)
        .map(|i| Population {
            count: 1,
            center_um: if i < 4 {
                [
                    [-0.1, 0.0, 0.0],
                    [0.1, 0.0, 0.0],
                    [-12.0, 0.0, 0.0],
                    [-12.0, 3.0, 0.0],
                ][i]
            } else {
                std::array::from_fn(|_| rng.random_range(-18.0..18.0))
            },
            radius_um: 0.0,
            diameter_um: if i < 2 {
                8.0
            } else {
                rng.random_range(0.5..8.0)
            },
            movement_um: 0.0,
            growth_um3_per_step: 0.0,
            divide_at_um: None,
            division: None,
            chemotaxis: None,
            field_rules: Vec::new(),
            interaction: None,
        })
        .collect();
    let colony = Colony::new([-20.0, 20.0], 42, &populations).unwrap();
    let cells = colony.cells();
    let actual = net_forces(cells, pinned_settings(), &mut rng, None);
    for (i, cell) in cells.iter().enumerate() {
        let mut expected = [0.0; 3];
        for (j, neighbor) in cells.iter().enumerate() {
            if i == j {
                continue;
            }
            let delta: [f64; 3] =
                std::array::from_fn(|axis| cell.position_um[axis] - neighbor.position_um[axis]);
            let distance = delta.iter().map(|x| x * x).sum::<f64>().sqrt();
            let a = cell.diameter_um() / 2.0 + 1.5;
            let b = neighbor.diameter_um() / 2.0 + 1.5;
            if distance < a + b {
                let overlap = a + b - distance;
                let magnitude = 2.0 * overlap - (a * b * overlap / (a + b)).sqrt();
                for axis in 0..3 {
                    expected[axis] += magnitude * delta[axis] / distance;
                }
            }
        }
        assert!(
            (actual[i] - Vector3::from(expected)).norm() < 1e-11,
            "slot {i}"
        );
    }
}

/// Verify the coincident fallback is shared by both cells and has zero pair net force.
#[test]
fn coincident_pair_reaction_is_opposite() {
    use crate::PopulationId;
    let cells = [1, 2].map(|id| Cell {
        id,
        position_um: [0.0; 3],
        population: PopulationId::from_index(0),
        arrested: false,
        volume_um3: 1.0,
    });
    let forces = net_forces(
        &cells,
        pinned_settings(),
        &mut SmallRng::seed_from_u64(42),
        None,
    );
    assert!(forces[0].norm() > 0.0);
    assert_eq!(forces[0], -forces[1]);
}

/// Exercise exact adherence equality, displacement scaling and caps, and full-sphere walls.
#[test]
fn force_integration_applies_adherence_mass_timestep_and_wall_limits() {
    use crate::PopulationId;
    let make_cells = || {
        [(-16.0, 1), (-14.0, 2)].map(|(x, id)| Cell {
            id,
            position_um: [x, 0.0, 0.0],
            population: PopulationId::from_index(0),
            arrested: true,
            volume_um3: crate::math::sphere_volume(8.0),
        })
    };
    let mut rng = SmallRng::seed_from_u64(42);
    let mut cells = make_cells();
    let force = net_forces(&cells, pinned_settings(), &mut rng, None)[1].norm();
    let mut settings = SphericalMechanics {
        time_step_min: 2.0,
        adherence: force,
        max_displacement_um: 0.25,
        ..pinned_settings()
    };
    integrate_forces(&mut cells, [-20.0, 20.0], settings, &mut rng, None);
    assert_eq!(cells[1].position_um[0], -14.0);

    settings.adherence = 0.0;
    integrate_forces(&mut cells, [-20.0, 20.0], settings, &mut rng, None);
    assert_eq!(cells[0].position_um[0], -16.0);
    assert!((cells[1].position_um[0] - (-14.0 + 2.0 * force / cells[1].volume_um3)).abs() < 1e-12);

    settings.time_step_min = 100.0;
    cells = make_cells();
    integrate_forces(&mut cells, [-20.0, 20.0], settings, &mut rng, None);
    assert_eq!(cells[0].position_um[0], -16.0);
    assert_eq!(cells[1].position_um[0], -13.75);
}

/// Exercise snapshot-based mechanics on empty, sparse, and densely packed mixed-size
/// colonies. Replaying each layout checks that fallback draws and traversal stay ordered.
///
/// # Panics
/// Panics if a step changes IDs, escapes the walls, or differs on replay.
#[test]
fn force_worlds_remain_bounded_and_replay_across_layouts() {
    use crate::{Population, World};

    // The dense case starts coincident to exercise seeded fallback as well as pair forces.
    for (count, seed_radius) in [(0, 0.0), (1, 12.0), (48, 0.0)] {
        let populations = [(2.0, -4.0), (4.0, 4.0)].map(|(diameter, x)| Population {
            count,
            center_um: [if count == 48 { 0.0 } else { x }, 0.0, 0.0],
            radius_um: seed_radius,
            diameter_um: diameter,
            movement_um: 0.0,
            growth_um3_per_step: 0.0,
            divide_at_um: None,
            division: None,
            chemotaxis: None,
            field_rules: Vec::new(),
            interaction: None,
        });
        let make_world = || {
            World::new([-20.0, 20.0], 42, &populations, Vec::new())
                .unwrap()
                .with_spherical_mechanics(pinned_settings())
        };
        let mut first = make_world();
        let mut replay = make_world();
        for step in 1..=6 {
            first.step().unwrap();
            replay.step().unwrap();
            assert_eq!(first.step_index(), step);
            assert_eq!(first.cells().len(), 2 * count as usize);
            for (slot, (cell, repeated)) in first.cells().iter().zip(replay.cells()).enumerate() {
                assert_eq!(cell.id, slot as u64 + 1);
                assert_eq!(cell.id, repeated.id);
                assert_eq!(cell.position_um, repeated.position_um);
                let radius = cell.diameter_um() / 2.0;
                assert!(
                    cell.position_um
                        .iter()
                        .all(|x| (-20.0 + radius..=20.0 - radius).contains(x))
                );
            }
        }
    }
}

/// Compare forces and the next random draw after batches containing coincident pairs.
#[test]
fn staged_pair_rows_preserve_sums_and_fallback_draws() {
    use crate::PopulationId;
    // Adjacent IDs share centers and radii vary, exercising both the draw and analytic branches.
    let cells: Vec<_> = (0..550)
        .map(|index| Cell {
            id: index as u64,
            population: PopulationId::from_index(0),
            position_um: [(index / 2 % 17) as f64, (index / 34) as f64, 0.0],
            volume_um3: crate::math::sphere_volume(3.0 + (index % 3) as f64),
            arrested: false,
        })
        .collect();
    let mut reference_rng = SmallRng::seed_from_u64(42);
    let reference = net_forces(&cells, pinned_settings(), &mut reference_rng, None);
    let next = reference_rng.random::<u64>();
    for workers in [2, 4] {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(workers)
            .build()
            .unwrap();
        let mut rng = SmallRng::seed_from_u64(42);
        let result = net_forces(&cells, pinned_settings(), &mut rng, Some(&pool));
        assert!(
            reference
                .iter()
                .flatten()
                .zip(result.iter().flatten())
                .all(|(left, right)| left.to_bits() == right.to_bits())
        );
        assert_eq!(rng.random::<u64>(), next);
    }
}
