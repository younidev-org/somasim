//! Public world tests for visibility and rejection across phase boundaries.

use somasim_core::{FieldRule, Population, ScalarField, World};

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
    assert_eq!(world.cells()[0].diameter_um(), 1.0);
    assert_eq!(world.fields()[0].as_ref().unwrap().range_um(), [0.0; 2]);
}
