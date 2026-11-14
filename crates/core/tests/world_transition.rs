//! Verify the completed-state contract through the public world API.
//!
//! Run small worlds with controlled births, removals, field exchange, and gradient response.
//! Check which identities and concentrations are visible at each completed boundary, along
//! with the state retained on rejection.
//!
//! These tests use public construction and observation so they exercise the same contract
//! available to runtime callers. Private numerical tests cover individual operations
//! separately.

use somasim_core::{FieldRule, Population, ScalarField, World};

/// Remove the first founder and divide the second during the same step. This forces the
/// parent into a different storage slot and publishes its daughter at the completed boundary.
///
/// # Panics
/// Panics if lookup confuses a stable ID with a slot or exposes the wrong generation.
#[test]
fn live_id_lookup_tracks_compaction_and_births() {
    // At zero concentration, only the founder with a lethal threshold is removed.
    let victim = Population {
        count: 1,
        center_um: [-10.0, 0.0, 0.0],
        radius_um: 0.0,
        diameter_um: 2.0,
        movement_um: 0.0,
        growth_um3_per_step: 0.0,
        divide_at_um: None,
        division: None,
        chemotaxis: None,
        field_rules: vec![FieldRule {
            field_index: 0,
            consume_um_per_step: 0.0,
            secrete_um_per_step: 0.0,
            arrest_below_um: None,
            die_below_um: Some(1.0),
        }],
        interaction: None,
    };
    // Start at the threshold to divide exactly once without further growth.
    let parent = Population {
        center_um: [10.0, 0.0, 0.0],
        divide_at_um: Some(2.0),
        division: None,
        chemotaxis: None,
        field_rules: Vec::new(),
        interaction: None,
        ..victim
    };
    let bounds = [-20.0, 20.0];
    let field = ScalarField::new(bounds, 5, [0.0; 2], 0.0, 0.0).unwrap();
    let mut world = World::new(bounds, 42, &[victim, parent], vec![Some(field)]).unwrap();

    // Check founder lookup and keep the future daughter invisible before commit.
    assert!(std::ptr::eq(world.cell(1).unwrap(), &world.cells()[0]));
    assert!(std::ptr::eq(world.cell(2).unwrap(), &world.cells()[1]));
    assert!(world.cell(3).is_none());

    world.step().unwrap();

    // Lookup must return the actual live slot after compaction and append.
    assert!(world.cell(1).is_none());
    assert!(std::ptr::eq(world.cell(2).unwrap(), &world.cells()[0]));
    assert!(std::ptr::eq(world.cell(3).unwrap(), &world.cells()[1]));
    assert_eq!(
        world.cell(3).unwrap().population,
        world.cell(2).unwrap().population
    );
    assert!(world.cell(u64::MAX).is_none());
}

/// Drive one cell’s fate through its own secretion. The completed field shows the secretion
/// immediately, while the cell first observes it on the next step.
#[test]
fn completed_step_exposes_cell_and_field_changes_together() {
    let population = Population {
        count: 1,
        center_um: [0.0; 3],
        radius_um: 0.0,
        diameter_um: 1.0,
        movement_um: 0.0,
        growth_um3_per_step: 1.0,
        divide_at_um: None,
        division: None,
        chemotaxis: None,
        field_rules: vec![FieldRule {
            field_index: 0,
            consume_um_per_step: 0.0,
            secrete_um_per_step: 2.0,
            arrest_below_um: Some(1.0),
            die_below_um: None,
        }],
        interaction: None,
    };
    let bounds = [-20.0, 20.0];
    let field = ScalarField::new(bounds, 5, [0.0; 2], 0.0, 0.0).unwrap();
    let mut world = World::new(bounds, 42, &[population], vec![Some(field)]).unwrap();

    assert_eq!(world.step_index(), 0);
    assert_eq!(world.cells()[0].diameter_um(), 1.0);
    assert_eq!(world.fields()[0].as_ref().unwrap().range_um(), [0.0; 2]);

    world.step().unwrap();
    assert_eq!(world.step_index(), 1);
    assert!(world.cells()[0].arrested);
    assert_eq!(world.cells()[0].diameter_um(), 1.0);
    assert_eq!(world.fields()[0].as_ref().unwrap().range_um(), [0.0, 2.0]);

    world.step().unwrap();
    assert_eq!(world.step_index(), 2);
    assert!(!world.cells()[0].arrested);
    assert!(world.cells()[0].diameter_um() > 1.0);
    assert_eq!(world.fields()[0].as_ref().unwrap().range_um(), [0.0, 4.0]);
}

/// Reference an inactive field slot and attempt a step. Verify the public index, cell, and
/// field views still describe the last completed state.
#[test]
fn rejected_step_keeps_the_world_at_its_last_completed_state() {
    let population = Population {
        count: 1,
        center_um: [0.0; 3],
        radius_um: 0.0,
        diameter_um: 1.0,
        movement_um: 0.0,
        growth_um3_per_step: 1.0,
        divide_at_um: None,
        division: None,
        chemotaxis: None,
        field_rules: vec![FieldRule {
            field_index: 1,
            consume_um_per_step: 0.0,
            secrete_um_per_step: 2.0,
            arrest_below_um: None,
            die_below_um: None,
        }],
        interaction: None,
    };
    let bounds = [-20.0, 20.0];
    let mut field = ScalarField::new(bounds, 5, [0.0; 2], 0.0, 0.0).unwrap();
    field.configure_region(|_| true, None, 2.0);
    let mut world = World::new(bounds, 42, &[population], vec![Some(field), None]).unwrap();

    assert!(world.step().is_err());
    assert_eq!(world.step_index(), 0);
    assert_eq!(world.cells()[0].id, 1);
    // A failed transition leaves the identity index on the same completed state.
    assert!(std::ptr::eq(world.cell(1).unwrap(), &world.cells()[0]));
    assert!(world.cell(2).is_none());
    assert_eq!(world.cells()[0].diameter_um(), 1.0);
    assert_eq!(world.fields()[0].as_ref().unwrap().range_um(), [0.0; 2]);
}

/// Compete for one node with a cell that would otherwise divide. Its final
/// secretion can feed the next cell's uptake, but cannot change that cell's
/// already observed arrest decision.
#[test]
fn field_death_blocks_division_and_exchanges_commit_in_cell_order() {
    let bounds = [-20.0, 20.0];
    let field = ScalarField::new(bounds, 5, [1.0; 2], 0.0, 0.0).unwrap();
    let victim = Population {
        count: 1,
        center_um: [0.0; 3],
        radius_um: 0.0,
        diameter_um: 2.0,
        movement_um: 0.0,
        growth_um3_per_step: 0.0,
        divide_at_um: Some(2.0),
        division: None,
        chemotaxis: None,
        field_rules: vec![FieldRule {
            field_index: 0,
            consume_um_per_step: 4.0,
            secrete_um_per_step: 4.0,
            arrest_below_um: None,
            die_below_um: Some(2.0),
        }],
        interaction: None,
    };
    let receiver = Population {
        interaction: None,
        divide_at_um: None,
        division: None,
        chemotaxis: None,
        field_rules: vec![FieldRule {
            field_index: 0,
            consume_um_per_step: 3.0,
            secrete_um_per_step: 1.0,
            arrest_below_um: Some(2.0),
            die_below_um: None,
        }],
        ..victim
    };

    let mut world = World::from_resolved(
        bounds,
        42,
        1.0,
        &[victim, receiver],
        vec![Some(field)],
        None,
    )
    .unwrap();
    world.step().unwrap();

    // Death beats division while preserving the final exchange: 1 → 4 → 2.
    assert!(world.cell(1).is_none());
    assert!(world.cell(3).is_none());
    assert!(world.cell(2).unwrap().arrested);
    assert_eq!(world.fields()[0].as_ref().unwrap().range_um(), [1.0, 2.0]);
}

/// Reject a missing grid dependency during checked construction, even when the
/// population has no founders. A declaration still defines executable rules.
#[test]
fn checked_world_rejects_unavailable_field_before_stepping() {
    let population = Population {
        count: 0,
        center_um: [0.0; 3],
        radius_um: 0.0,
        diameter_um: 1.0,
        movement_um: 0.0,
        growth_um3_per_step: 0.0,
        divide_at_um: None,
        division: None,
        chemotaxis: None,
        field_rules: vec![FieldRule {
            field_index: 0,
            consume_um_per_step: 1.0,
            secrete_um_per_step: 0.0,
            arrest_below_um: None,
            die_below_um: None,
        }],
        interaction: None,
    };

    let result = World::from_resolved([-20.0, 20.0], 42, 1.0, &[population], vec![None], None);
    assert!(result.is_err_and(|error| error.to_string().contains("unavailable scalar field")));
}

/// Introduce a regional source after the first observation. The cell stays
/// still for a flat starting grid and follows the new slope on the next step.
#[test]
fn chemotaxis_observes_regional_source_on_the_next_transition() {
    let bounds = [-20.0, 20.0];
    let mut field = ScalarField::new(bounds, 5, [0.0; 2], 0.0, 0.0).unwrap();
    field.configure_region(|p| p == [10.0, 0.0, 0.0], None, 2.0);
    let population = Population {
        count: 1,
        center_um: [0.0; 3],
        radius_um: 0.0,
        diameter_um: 2.0,
        movement_um: 0.0,
        growth_um3_per_step: 0.0,
        divide_at_um: None,
        division: None,
        chemotaxis: Some(somasim_core::ChemotaxisRule {
            field_index: 0,
            movement_um: 2.0,
        }),
        field_rules: Vec::new(),
        interaction: None,
    };
    let mut world =
        World::from_resolved(bounds, 42, 1.0, &[population], vec![Some(field)], None).unwrap();

    world.step().unwrap();
    assert_eq!(world.cell(1).unwrap().position_um, [0.0; 3]);
    world.step().unwrap();
    assert_eq!(world.cell(1).unwrap().position_um, [2.0, 0.0, 0.0]);
}
