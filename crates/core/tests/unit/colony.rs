//! Verify seeded colony initialization, lifecycle effects, and interaction order.
//!
//! Use controlled cell counts, positions, and rules to make expected births, removals, and
//! motion observable. Compare indexed candidate coverage against brute-force cases and check
//! that capacity rejection preserves cells, IDs, fields, and tentative RNG draws across
//! retry.
//!
//! Access private storage and random state where needed because equal endpoint counts alone
//! would miss changes to draw assignment or ID lookup. Public world tests independently
//! cover completed-state visibility.

use super::*;
use crate::{
    FieldRule, InteractionRule,
    behavior::killed_cells,
    environment::{mechanics::relax_contacts, spatial::SpatialGrid},
};
use proptest::prelude::*;
use rand::RngExt;

/// Create a stationary founder population for focused tests. Override only the mechanisms
/// under test so movement, growth, and exchange cannot obscure their effects.
fn population(count: u32) -> Population {
    Population {
        count,
        center_um: [0.0; 3],
        radius_um: 0.0,
        diameter_um: 8.0,
        movement_um: 0.0,
        growth_um3_per_step: 0.0,
        divide_at_um: None,
        division: None,
        chemotaxis: None,
        field_rules: Vec::new(),
        interaction: None,
    }
}

// Scalar reference used by the brute-force neighbor check.
/// Compute a scalar Euclidean norm for reference calculations. Keep this independent of the
/// engine vector library for brute-force comparisons.
fn norm([x, y, z]: [f64; 3]) -> f64 {
    (x * x + y * y + z * z).sqrt()
}

/// Measure center separation for geometric assertions. Comparing it with cell diameters
/// distinguishes touching spheres from residual overlap.
fn distance(a: &Cell, b: &Cell) -> f64 {
    norm(std::array::from_fn(|axis| {
        a.position_um[axis] - b.position_um[axis]
    }))
}

/// Compare two runs with the same seed and one with a different seed. Check ID order and
/// containment to detect changes to founder draw order or the sampled volume.
#[test]
fn seeding_replays_ordered_ids_and_positions_inside_the_seed_ball() {
    let mut rules = population(4);
    rules.center_um = [10.0, -5.0, 2.0];
    rules.radius_um = 3.0;
    let a = Colony::new([-80.0, 80.0], 42, std::slice::from_ref(&rules)).unwrap();
    let b = Colony::new([-80.0, 80.0], 42, std::slice::from_ref(&rules)).unwrap();
    let c = Colony::new([-80.0, 80.0], 43, std::slice::from_ref(&rules)).unwrap();
    assert_eq!(a.cells().len(), 4);
    assert_eq!(b.cells().len(), 4);
    for (index, (first, replay)) in a.cells().iter().zip(b.cells()).enumerate() {
        assert_eq!(first.id, (index + 1) as u64);
        assert_eq!(first.id, replay.id);
        assert_eq!(first.position_um, replay.position_um);
        let offset = std::array::from_fn(|axis| first.position_um[axis] - rules.center_um[axis]);
        assert!(norm(offset) <= rules.radius_um);
    }
    assert_ne!(a.cells()[0].position_um, c.cells()[0].position_um);
}

/// Replay one moving cell away from other cells and walls. The fixture isolates the seeded
/// movement offset and its configured maximum length.
#[test]
fn movement_is_seeded_and_bounded_per_step() {
    let mut rules = population(1);
    rules.movement_um = 2.0;
    let mut a = Colony::new([-80.0, 80.0], 42, &[rules]).unwrap();
    let mut rules = population(1);
    rules.movement_um = 2.0;
    let mut b = Colony::new([-80.0, 80.0], 42, &[rules]).unwrap();
    for _ in 0..8 {
        let previous = a.cells()[0].position_um;
        a.step(&mut []).unwrap();
        b.step(&mut []).unwrap();
        let position = a.cells()[0].position_um;
        assert_eq!(position, b.cells()[0].position_um);
        let displacement = norm(std::array::from_fn(|axis| position[axis] - previous[axis]));
        assert!(displacement > 0.0 && displacement <= 2.0);
    }
}

/// Place neighbors inside and exactly on the cutoff and include an excluded population. Check
/// both survivor IDs and skipped exchange so targeting and lifecycle timing are covered.
#[test]
fn interactions_remove_only_targets_strictly_within_range() {
    let mut attacker = population(1);
    attacker.interaction = Some(InteractionRule {
        target_populations: [0, 1, 2].map(PopulationId::from_index).to_vec(),
        radius_um: 12.0,
        kill_probability: 1.0,
    });
    let mut near = population(1);
    near.center_um = [10.0, 0.0, 0.0];
    near.field_rules = vec![FieldRule {
        field_index: 0,
        secrete_um_per_step: 0.0,
        consume_um_per_step: 1.0,
        arrest_below_um: Some(0.0),
        die_below_um: None,
    }];
    let mut edge = population(1);
    edge.center_um = [0.0, 12.0, 0.0];
    let mut non_target = population(1);
    non_target.center_um = [-10.0, 0.0, 0.0];
    let mut colony = Colony::new([-80.0, 80.0], 42, &[attacker, near, edge, non_target]).unwrap();
    let oxygen = ScalarField::new([-80.0, 80.0], 5, [10.0; 2], 0.0, 0.0).unwrap();
    let mut fields = [Some(oxygen)];
    colony.step(&mut fields).unwrap();
    assert_eq!(
        colony
            .cells()
            .iter()
            .map(|cell| cell.id)
            .collect::<Vec<_>>(),
        [1, 3, 4]
    );
    assert_eq!(fields[0].as_ref().unwrap().range_um(), [10.0; 2]);
}

/// Find a seed where adding a second eligible attacker changes the outcome. This verifies that
/// a failed attack does not preempt another attacker’s draw.
#[test]
fn two_attackers_each_get_a_chance_to_kill_the_same_target() {
    let survives = |seed, second_probability| {
        let mut first = population(1);
        first.center_um = [9.0, 0.0, 0.0];
        first.interaction = Some(InteractionRule {
            target_populations: vec![PopulationId::from_index(2)],
            radius_um: 10.0,
            kill_probability: 0.5,
        });
        let mut second = population(1);
        second.center_um = [-9.0, 0.0, 0.0];
        second.interaction = Some(InteractionRule {
            kill_probability: second_probability,
            ..first.interaction.clone().unwrap()
        });
        let mut colony = Colony::new([-80.0, 80.0], seed, &[first, second, population(1)]).unwrap();
        colony.step(&mut []).unwrap();
        colony.cells().len() == 3
    };
    assert!((1..=128).any(|seed| survives(seed, 0.0) && !survives(seed, 0.5)));
}

/// Compare indexed queries with exhaustive distances across several widths. Add exact
/// boundaries and coincident points to exercise cases ordinary random positions rarely hit.
#[test]
fn spatial_candidates_cover_brute_force_neighbors() {
    let mut rng = SmallRng::seed_from_u64(52);
    let positions: Vec<_> = (0..128)
        .map(|_| std::array::from_fn(|_| rng.random_range(-20.0..20.0)))
        .collect();
    for radius in [0.05, 1.0, 7.0, 45.0] {
        let mut positions = positions.clone();
        // Exercise opposite sides of zero, diagonal bucket boundaries, and exact cutoff.
        positions.extend([
            [-radius / 100.0; 3],
            [0.0; 3],
            [0.0; 3],
            [radius, 0.0, 0.0],
            [radius * 0.99; 3],
            [radius; 3],
        ]);
        let grid = SpatialGrid::new(positions.iter().copied(), radius);
        for (i, position) in positions.iter().enumerate() {
            let in_range = |j: usize| {
                j != i
                    && norm(std::array::from_fn(|axis| {
                        position[axis] - positions[j][axis]
                    })) < radius
            };
            let expected: Vec<_> = (0..positions.len()).filter(|&j| in_range(j)).collect();
            let mut neighbors: Vec<_> = grid.candidates(i).filter(|&j| in_range(j)).collect();
            neighbors.sort_unstable();
            assert_eq!(neighbors, expected);
        }
    }
}

proptest! {
    /// Generate layouts whose maximum pair cutoff fits within the bucket width. Compare
    /// filtered candidates with exact brute force so missed or duplicate pairs shrink to a
    /// reproducible case.
    #[test]
    fn spatial_candidates_cover_mixed_radius_contacts(
        width in prop_oneof![Just(0.05), Just(1.0), Just(45.0), 0.05_f64..45.0],
        layout in prop::collection::vec(
            (prop::array::uniform3(-32_i16..=32), 1_u8..=16),
            0..48,
        ),
    ) {
        // Quantized centers exercise exact bucket faces and coincident cells.
        // The radii sum never exceeds the bucket width, as in the contact solver.
        let cells: Vec<_> = layout.into_iter()
            .map(|(center, radius)| {
                (center.map(|axis| f64::from(axis) * width / 8.0), f64::from(radius) * width / 32.0)
            })
            .collect();
        let grid = SpatialGrid::new(cells.iter().map(|&(center, _)| center), width);
        for (i, &(center, radius)) in cells.iter().enumerate() {
            let overlaps = |j: usize| {
                let (other, other_radius) = cells[j];
                i != j
                    && norm(std::array::from_fn(|axis| center[axis] - other[axis]))
                        < radius + other_radius
            };
            let expected: Vec<_> = (0..cells.len()).filter(|&j| overlaps(j)).collect();
            let mut actual: Vec<_> = grid.candidates(i).filter(|&j| overlaps(j)).collect();
            actual.sort_unstable();
            prop_assert_eq!(actual, expected, "cell {}", i);
        }
    }
}

/// Start equal cells at one center so contact needs a random direction. The final separation
/// and symmetry check that the fallback moves both cells without shifting the midpoint.
#[test]
fn coincident_pair_separates_symmetrically() {
    let mut colony = Colony::new([-80.0, 80.0], 42, &[population(2)]).unwrap();
    colony.step(&mut []).unwrap();
    let [a, b] = colony.cells() else {
        panic!("expected two cells")
    };
    assert!((distance(a, b) - 8.0).abs() < 1e-10);
    assert_eq!(a.position_um, b.position_um.map(|value| -value));
}

/// Place unequal spheres on one axis with a known overlap. The expected positions pin the
/// current equal-correction policy before any wall clamping.
#[test]
fn contact_splits_overlap_equally_for_a_mixed_radius_pair() {
    let large = population(1);
    let mut small = population(1);
    small.diameter_um = 4.0;
    small.center_um = [4.0, 0.0, 0.0];
    let mut colony = Colony::new([-80.0, 80.0], 42, &[large, small]).unwrap();

    relax_contacts(&mut colony.agents.cells, colony.bounds_um, &mut colony.rng);

    assert_eq!(colony.cells()[0].position_um, [-1.0, 0.0, 0.0]);
    assert_eq!(colony.cells()[1].position_um, [5.0, 0.0, 0.0]);
}

/// Exercise coincident cells at the supported minimum diameter. This catches a stopping
/// tolerance that could swallow the entire overlap of small cells.
#[test]
fn minimum_size_coincident_cells_separate() {
    let mut rules = population(2);
    rules.diameter_um = 0.01;
    let mut colony = Colony::new([-80.0, 80.0], 42, &[rules]).unwrap();
    colony.step(&mut []).unwrap();
    let [a, b] = colony.cells() else {
        panic!("expected two cells")
    };
    assert!((distance(a, b) - 0.01).abs() < 1e-10);
}

/// Trigger one division at the configured threshold. Check the retained ID, the new ID, volume
/// balance, and contact spacing together.
#[test]
fn division_conserves_volume_and_stages_one_daughter() {
    let mut rules = population(1);
    rules.divide_at_um = Some(8.0);
    let mut colony = Colony::new([-80.0, 80.0], 42, &[rules]).unwrap();
    let volume = colony.cells()[0].volume_um3;
    colony.step(&mut []).unwrap();
    let [a, b] = colony.cells() else {
        panic!("expected two cells")
    };
    assert_eq!([a.id, b.id], [1, 2]);
    assert!((a.volume_um3 + b.volume_um3 - volume).abs() < 1e-10);
    assert!(distance(a, b) + 1e-10 >= a.diameter_um());
}

/// Remove a cell while a different population divides in the same step. Verify stable IDs and
/// inherited rules, then show that the daughter grows only on the following step.
#[test]
fn division_keeps_survivor_ids_after_removal_and_defers_daughter_growth() {
    let survivor = population(1);
    let mut victim = population(1);
    victim.field_rules = vec![FieldRule {
        field_index: 0,
        secrete_um_per_step: 0.0,
        consume_um_per_step: 0.0,
        arrest_below_um: Some(1.0),
        die_below_um: Some(1.0),
    }];
    let mut parent = population(1);
    parent.center_um = [30.0, 0.0, 0.0];
    parent.divide_at_um = Some(8.0);
    parent.growth_um3_per_step = 10.0;
    let mut colony = Colony::new([-80.0, 80.0], 42, &[survivor, victim, parent]).unwrap();
    let field = ScalarField::new([-80.0, 80.0], 5, [0.0; 2], 0.0, 0.0).unwrap();
    let mut fields = [Some(field)];
    let parent_volume = colony.cells()[2].volume_um3;

    colony.step(&mut fields).unwrap();
    let ids = |colony: &Colony| {
        colony
            .cells()
            .iter()
            .map(|cell| cell.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&colony), [1, 3, 4]);
    assert_eq!(colony.cells()[2].population, PopulationId::from_index(2));
    assert_eq!(colony.cells()[2].volume_um3, parent_volume / 2.0);

    colony.step(&mut fields).unwrap();
    assert_eq!(ids(&colony), [1, 3, 4]);
    assert_eq!(colony.cells()[2].volume_um3, parent_volume / 2.0 + 10.0);
}

/// Seed and move a sphere whose diameter equals the domain width. Both operations must end at
/// the unique center that fits the walls.
#[test]
fn domain_width_cell_is_centered_on_every_axis() {
    let mut rules = population(1);
    rules.center_um = [0.0, 3.0, -3.0];
    rules.movement_um = 1.0;
    let mut colony = Colony::new([-4.0, 4.0], 42, &[rules]).unwrap();
    assert_eq!(colony.cells()[0].position_um, [0.0; 3]);
    colony.step(&mut []).unwrap();
    assert_eq!(colony.cells()[0].position_um, [0.0; 3]);
}

/// Pack a colony against a corner to stress repeated contact and confinement. Check bounds and
/// overlap after several steps rather than assuming a single pass resolves crowding.
#[test]
fn dense_contact_limits_overlap_and_keeps_cells_inside() {
    let mut rules = population(16);
    rules.center_um = [80.0; 3];
    let mut colony = Colony::new([-80.0, 80.0], 42, &[rules]).unwrap();
    for _ in 0..4 {
        colony.step(&mut []).unwrap();
    }
    for (index, a) in colony.cells().iter().enumerate() {
        assert!(
            a.position_um
                .iter()
                .all(|coordinate| (-76.0..=76.0).contains(coordinate))
        );
        for b in &colony.cells()[index + 1..] {
            assert!(
                distance(a, b) >= 7.9,
                "pair {}-{} separated by {}",
                a.id,
                b.id,
                distance(a, b)
            );
        }
    }
}

/// Let a cell reduce local oxygen over several steps. Verify arrest precedes removal and that
/// growth and movement pause while it is arrested.
#[test]
fn oxygen_uptake_arrests_division_and_low_oxygen_removes_cells() {
    let mut rules = population(1);
    rules.movement_um = 0.5;
    rules.divide_at_um = Some(9.0);
    rules.growth_um3_per_step = 50.0;
    rules.field_rules = vec![FieldRule {
        field_index: 0,
        secrete_um_per_step: 0.0,
        consume_um_per_step: 3.0,
        arrest_below_um: Some(6.0),
        die_below_um: Some(2.0),
    }];
    let mut colony = Colony::new([-20.0, 20.0], 42, &[rules]).unwrap();
    let oxygen = ScalarField::new([-20.0, 20.0], 5, [8.0, 40.0], 0.0, 0.0).unwrap();
    let mut fields = [Some(oxygen)];
    colony.step(&mut fields).unwrap();
    let diameter = colony.cells()[0].diameter_um();
    let position = colony.cells()[0].position_um;
    assert_ne!(position, [0.0; 3]);
    assert!(!colony.cells()[0].arrested);
    assert_eq!(fields[0].as_ref().unwrap().range_um(), [5.0, 40.0]);
    colony.step(&mut fields).unwrap();
    colony.step(&mut fields).unwrap();
    assert_eq!(colony.cells().len(), 1);
    assert!(colony.cells()[0].arrested);
    assert_eq!(colony.cells()[0].diameter_um(), diameter);
    assert_eq!(colony.cells()[0].position_um, position);
    colony.step(&mut fields).unwrap();
    assert!(colony.cells().is_empty());
}

/// Advance an engine with no live cells or fields. This guards phases that must accept an all-
/// dead or empty world without indexing a missing agent.
#[test]
fn empty_colony_can_step() {
    let mut colony = Colony::new([-80.0, 80.0], 42, &[]).unwrap();
    colony.step(&mut []).unwrap();
    assert!(colony.cells().is_empty());
}

/// Exercise exact threshold equality and conflicting outcomes on separate fields. Check the
/// final exchange so death priority cannot accidentally bypass secretion.
#[test]
fn field_thresholds_are_strict_and_death_overrides_arrest_after_exchange() {
    // One cell, two fields, and no transport or contact.
    for (arrest_signal, death_signal, expected_arrest) in [
        (2.0, 1.0, Some(false)),
        (1.0, 1.0, Some(true)),
        (1.0, 0.0, None),
    ] {
        let mut rules = population(1);
        rules.field_rules = vec![
            FieldRule {
                field_index: 0,
                consume_um_per_step: 0.0,
                secrete_um_per_step: 1.0,
                arrest_below_um: Some(2.0),
                die_below_um: None,
            },
            FieldRule {
                field_index: 1,
                consume_um_per_step: 0.0,
                secrete_um_per_step: 0.0,
                arrest_below_um: None,
                die_below_um: Some(1.0),
            },
        ];
        let bounds = [-80.0, 80.0];
        let mut fields = [arrest_signal, death_signal]
            .map(|value| Some(ScalarField::new(bounds, 5, [value; 2], 0.0, 0.0).unwrap()));
        let mut colony = Colony::new(bounds, 42, &[rules]).unwrap();

        colony.step(&mut fields).unwrap();

        assert_eq!(colony.cells().len(), usize::from(expected_arrest.is_some()));
        assert_eq!(
            colony.cells().first().map(|cell| cell.arrested),
            expected_arrest
        );
        assert_eq!(
            fields[0].as_ref().unwrap().sample([0.0; 3]),
            arrest_signal + 1.0
        );
    }
}

/// Reject a division step whose projected count exceeds capacity. Check cell state and the
/// next ID so the failed step cannot leave partially committed births.
#[test]
fn cell_limit_leaves_the_previous_generation_intact() {
    let mut rules = population((MAX_CELLS / 2 + 1) as u32);
    rules.divide_at_um = Some(8.0);
    let mut colony = Colony::new([-80.0, 80.0], 42, &[rules]).unwrap();
    let volume = colony.cells()[0].volume_um3;
    assert!(colony.step(&mut []).is_err());
    assert_eq!(colony.cells().len(), MAX_CELLS / 2 + 1);
    assert_eq!(colony.cells()[0].volume_um3, volume);
    assert_eq!(colony.cells()[0].position_um, [0.0; 3]);
    assert_eq!(colony.agents.next_id, (MAX_CELLS / 2 + 2) as u64);
}

/// Trigger an eligible attack before capacity rejection. Retry the unchanged
/// transition and compare the RNG, agent storage, ID lookup, and full field after
/// each attempt to show that neither attempt reached the commit boundary.
#[test]
fn rejected_capacity_discards_staged_interaction_draws() {
    let bounds = [-80.0, 80.0];
    let mut dividers = population((MAX_CELLS / 2 + 1) as u32);
    dividers.divide_at_um = Some(8.0);
    dividers.field_rules.push(FieldRule {
        field_index: 0,
        consume_um_per_step: 0.0,
        secrete_um_per_step: 1.0,
        arrest_below_um: None,
        die_below_um: None,
    });
    let mut attacker = population(1);
    attacker.center_um = [30.0, 0.0, 0.0];
    attacker.interaction = Some(InteractionRule {
        target_populations: vec![PopulationId::from_index(2)],
        radius_um: 4.0,
        kill_probability: 0.5,
    });
    let mut target = population(1);
    target.center_um = [32.0, 0.0, 0.0];
    let mut colony = Colony::new(bounds, 42, &[dividers, attacker, target]).unwrap();
    let mut field = ScalarField::new(bounds, 5, [1.0; 2], 0.1, 0.0).unwrap();
    field.configure_region(|_| true, None, 2.0);
    let starting_field = field.values().to_vec();
    let mut fields = [Some(field)];
    let mut control = colony.rng.clone();
    let mut trial = colony.rng.clone();
    control.random::<f64>();
    killed_cells(colony.cells(), &colony.rules, &mut trial);
    assert_eq!(trial.random::<u64>(), control.random::<u64>());

    let next_id = colony.agents.next_id;
    let expected_draw = colony.rng.clone().random::<u64>();
    let starting_cells: Vec<_> = colony.cells().iter().map(cell_state).collect();
    for _ in 0..2 {
        let err = colony.step(&mut fields).unwrap_err();
        assert!(err.to_string().contains("live cells"));
        assert_eq!(colony.cells().len(), starting_cells.len());
        for (cell, state) in colony.cells().iter().zip(&starting_cells) {
            assert_eq!(cell_state(cell), *state);
            assert!(std::ptr::eq(colony.cell(cell.id).unwrap(), cell));
        }
        assert_eq!(colony.agents.next_id, next_id);
        assert!(colony.cell(next_id).is_none());
        assert_eq!(fields[0].as_ref().unwrap().values(), starting_field);
        assert_eq!(colony.rng.clone().random::<u64>(), expected_draw);
    }
}

/// Capture all live-cell properties to verify rollback after an attempted step.
///
/// # Parameters
/// - `cell`: Agent whose committed state is being compared.
///
/// # Returns
/// The agent's identity, population, position, volume and arrest state.
fn cell_state(cell: &Cell) -> (u64, PopulationId, [f64; 3], f64, bool) {
    (
        cell.id,
        cell.population,
        cell.position_um,
        cell.volume_um3,
        cell.arrested,
    )
}

/// Observe the division placement without contact forces and verify that the
/// newborn first exchanges on the second step.
#[test]
fn asymmetric_division_preserves_identity_volume_and_deferred_behavior() {
    let bounds = [-80.0, 80.0];
    let mut rules = population(1);
    rules.divide_at_um = Some(8.0);
    rules.division = Some(crate::DivisionRule {
        daughter_to_parent_ratio: 3.0,
        axis: Some([1.0, 0.0, 0.0]),
    });
    rules.field_rules.push(FieldRule {
        field_index: 0,
        consume_um_per_step: 0.0,
        secrete_um_per_step: 1.0,
        arrest_below_um: None,
        die_below_um: None,
    });
    let mut fields = [Some(
        ScalarField::new(bounds, 5, [0.0; 2], 0.0, 0.0).unwrap(),
    )];
    let no_force = SphericalMechanics {
        interaction_margin_um: 0.0,
        repulsion: 0.0,
        attraction: 0.0,
        time_step_min: 1.0,
        adherence: 0.0,
        max_displacement_um: 1.0,
    };
    let mut colony = Colony::new(bounds, 42, &[rules]).unwrap();
    let starting_volume = colony.cell(1).unwrap().volume_um3;

    colony
        .step_world(&mut fields, Some(no_force), false, 0, None, &mut |_, _| {})
        .unwrap();

    let parent = colony.cell(1).unwrap();
    let daughter = colony.cell(2).unwrap();
    assert_eq!(parent.population, daughter.population);
    assert_eq!(parent.volume_um3 + daughter.volume_um3, starting_volume);
    assert_eq!(daughter.volume_um3, 3.0 * parent.volume_um3);
    assert!((parent.position_um[0] + 0.75).abs() < 1e-12);
    assert!((daughter.position_um[0] - 0.25).abs() < 1e-12);
    assert_eq!(fields[0].as_ref().unwrap().sample([0.0; 3]), 1.0);

    colony
        .step_world(&mut fields, Some(no_force), false, 0, None, &mut |_, _| {})
        .unwrap();
    assert_eq!(fields[0].as_ref().unwrap().sample([0.0; 3]), 3.0);
}
