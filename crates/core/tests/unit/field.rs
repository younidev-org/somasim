use super::*;

#[test]
fn concentrations_keep_x_fastest_export_order() {
    let mut field = ScalarField::new([0.0, 4.0], 5, [0.0; 2], 0.0, 0.0).unwrap();
    field.configure_region(|p| p == [1.0, 2.0, 3.0], Some(7.0), 0.0);

    assert_eq!(field.sample([1.0, 2.0, 3.0]), 7.0);
    assert_eq!(field.sample([3.0, 2.0, 1.0]), 0.0);
    assert_eq!(field.values()[1 + 5 * (2 + 5 * 3)], 7.0);
}

#[test]
fn regional_overrides_follow_order_and_sources_add_only_at_interior_nodes() {
    let mut grid = ScalarField::new([0.0, 4.0], 5, [0.0, 10.0], 0.0, 0.0).unwrap();
    grid.configure_region(|[x, _, _]| x <= 2.0, Some(1.0), 2.0);
    grid.configure_region(|p| p == [2.0; 3], Some(3.0), 4.0);
    grid.configure_region(|_| false, Some(9.0), 5.0);
    assert_eq!(grid.sample([2.0; 3]), 3.0);
    grid.advance();
    assert_eq!(grid.sample([2.0; 3]), 9.0);
    assert_eq!(grid.sample([1.0, 2.0, 2.0]), 3.0);
    assert_eq!(grid.sample([3.0, 2.0, 2.0]), 0.0);
    assert_eq!(grid.sample([0.0, 2.0, 2.0]), 10.0);
}

#[test]
fn diffusion_preserves_uniform_concentration() {
    let mut field = ScalarField::new([0.0, 4.0], 5, [40.0, 40.0], 0.002, 0.0).unwrap();
    field.advance();
    assert_eq!(field.range_um(), [40.0, 40.0]);
}

#[test]
fn diffusion_moves_a_gradient_and_preserves_fixed_faces() {
    let mut field = ScalarField::new([0.0, 4.0], 5, [10.0, 0.0], 0.1, 0.05).unwrap();
    field.advance();
    // Center has six interior neighbors. The interior corner has three fixed neighbors.
    assert!((field.sample([2.0; 3]) - 9.5).abs() < 1e-12);
    assert!((field.sample([1.0; 3]) - 6.5).abs() < 1e-12);
    assert_eq!(field.sample([0.0, 2.0, 2.0]), 0.0);
}

#[test]
fn diffusion_spreads_an_impulse_to_all_six_axis_neighbors() {
    let mut field = ScalarField::new([0.0, 4.0], 5, [0.0, 0.0], 0.125, 0.0).unwrap();
    let center = field.node([2.0; 3]);
    field.values[center] = 8.0;
    field.advance();
    assert_eq!(field.sample([2.0; 3]), 2.0);
    for axis in 0..3 {
        for coordinate in [1.0, 3.0] {
            let mut position = [2.0; 3];
            position[axis] = coordinate;
            assert_eq!(field.sample(position), 1.0, "at {position:?}");
        }
    }
    assert_eq!(field.sample([1.0, 1.0, 2.0]), 0.0);
}

#[test]
fn uptake_decrements_only_the_sampled_interior_node_and_clamps_at_zero() {
    let mut field = ScalarField::new([0.0, 4.0], 5, [10.0, 40.0], 0.0, 0.0).unwrap();
    field.exchange([1.2; 3], 2.0, 0.0);
    assert_eq!(field.sample([1.0; 3]), 8.0);
    assert_eq!(field.sample([2.0; 3]), 10.0);
    field.exchange([1.0; 3], 12.0, 0.0);
    field.exchange([0.0; 3], 12.0, 0.0);
    assert_eq!(field.sample([1.0; 3]), 0.0);
    assert_eq!(field.sample([0.0; 3]), 40.0);
}

#[test]
fn nearest_node_sampling_rounds_midpoints_up_and_clamps_to_faces() {
    let mut field = ScalarField::new([-2.0, 2.0], 5, [0.0, 40.0], 0.0, 0.0).unwrap();
    field.configure_region(|p| p == [0.0; 3], Some(5.0), 0.0);
    assert_eq!(field.sample([-0.51, 0.0, 0.0]), 0.0);
    assert_eq!(field.sample([-0.5, 0.0, 0.0]), 5.0);
    assert_eq!(field.sample([0.49, 0.0, 0.0]), 5.0);
    assert_eq!(field.sample([0.5, 0.0, 0.0]), 0.0);
    assert_eq!(field.sample([-3.0, 0.0, 0.0]), 40.0);
    assert_eq!(field.sample([3.0, 0.0, 0.0]), 40.0);
}

#[test]
fn regional_source_spreads_during_the_same_field_advance() {
    let mut field = ScalarField::new([0.0, 4.0], 5, [0.0; 2], 0.125, 0.0).unwrap();
    field.configure_region(|p| p == [2.0; 3], None, 8.0);
    field.advance();
    assert_eq!(field.sample([2.0; 3]), 2.0);
    assert_eq!(field.sample([3.0, 2.0, 2.0]), 1.0);
}

#[test]
fn rejects_unstable_diffusion_and_decay_together() {
    assert!(ScalarField::new([0.0, 4.0], 5, [40.0, 40.0], 0.15, 0.2).is_err());
}
