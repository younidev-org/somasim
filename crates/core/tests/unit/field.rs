//! Check scalar-grid operations against analytically predictable concentrations.
//!
//! Small grids make axis order, boundary handling, exchange limits, gradients, and transport
//! updates directly inspectable. Uniform, linear, and localized inputs distinguish lookup or
//! stencil errors from changes in biological behavior.
//!
//! The tests live beside the field's private interface so they can exercise the grid without
//! constructing agents. Coupled tests separately check when those concentrations become
//! visible to cell rules.

use super::*;

/// Place a value at distinct x, y, and z coordinates. Check both lookup and flattened position
/// to catch an axis transpose at the export boundary.
#[test]
fn concentrations_keep_x_fastest_export_order() {
    let mut field = ScalarField::new([0.0, 4.0], 5, [0.0; 2], 0.0, 0.0).unwrap();
    field.configure_region(|p| p == [1.0, 2.0, 3.0], Some(7.0), 0.0);

    assert_eq!(field.sample([1.0, 2.0, 3.0]), 7.0);
    assert_eq!(field.sample([3.0, 2.0, 1.0]), 0.0);
    assert_eq!(field.values()[1 + 5 * (2 + 5 * 3)], 7.0);
}

/// Overlap regional declarations to check that initialization follows declaration order while
/// supply adds. Include empty and face cases so sources cannot change prescribed boundaries.
#[test]
fn regional_overrides_follow_order_and_sources_add_only_at_interior_nodes() {
    let mut grid = ScalarField::new([0.0, 4.0], 5, [0.0, 10.0], 0.0, 0.0).unwrap();
    grid.configure_region(|[x, _, _]| x <= 2.0, Some(1.0), 2.0);
    grid.configure_region(|p| p == [2.0; 3], Some(3.0), 4.0);
    grid.configure_region(|_| false, Some(9.0), 5.0);
    assert_eq!(grid.sample([2.0; 3]), 3.0);
    grid.advance(None);
    assert_eq!(grid.sample([2.0; 3]), 9.0);
    assert_eq!(grid.sample([1.0, 2.0, 2.0]), 3.0);
    assert_eq!(grid.sample([3.0, 2.0, 2.0]), 0.0);
    assert_eq!(grid.sample([0.0, 2.0, 2.0]), 10.0);
}

/// Advance a uniform grid with diffusion alone. An exact constant result guards against
/// spurious gradients that could change threshold responses.
#[test]
fn diffusion_preserves_uniform_concentration() {
    let mut field = ScalarField::new([0.0, 4.0], 5, [40.0, 40.0], 0.002, 0.0).unwrap();
    field.advance(None);
    assert_eq!(field.range_um(), [40.0, 40.0]);
}

/// Check the analytic interior and near-wall updates when diffusion and decay both act. The
/// fixed face must continue to represent the external supply.
#[test]
fn diffusion_moves_a_gradient_and_preserves_fixed_faces() {
    let mut field = ScalarField::new([0.0, 4.0], 5, [10.0, 0.0], 0.1, 0.05).unwrap();
    field.advance(None);
    // Center has six interior neighbors. The interior corner has three fixed neighbors.
    assert!((field.sample([2.0; 3]) - 9.5).abs() < 1e-12);
    assert!((field.sample([1.0; 3]) - 6.5).abs() < 1e-12);
    assert_eq!(field.sample([0.0, 2.0, 2.0]), 0.0);
}

/// Seed one interior impulse to verify the stencil in three dimensions. The diagonal check
/// catches accidental inclusion of neighbors outside the six axes.
#[test]
fn diffusion_spreads_an_impulse_to_all_six_axis_neighbors() {
    let mut field = ScalarField::new([0.0, 4.0], 5, [0.0, 0.0], 0.125, 0.0).unwrap();
    let center = field.node([2.0; 3]);
    field.values[center] = 8.0;
    field.advance(None);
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

/// Exercise an off-node cell and uptake greater than available concentration. The surrounding
/// and face samples show that only the selected interior node can change.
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

/// Sample just below and at grid midpoints and beyond each end. These cases pin the lookup
/// behavior used by both sensing and exchange.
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

/// Apply a source at one node and check its neighbor after one advance. This distinguishes
/// supply before diffusion from supply deferred until the next step.
#[test]
fn regional_source_spreads_during_the_same_field_advance() {
    let mut field = ScalarField::new([0.0, 4.0], 5, [0.0; 2], 0.125, 0.0).unwrap();
    field.configure_region(|p| p == [2.0; 3], None, 8.0);
    field.advance(None);
    assert_eq!(field.sample([2.0; 3]), 2.0);
    assert_eq!(field.sample([3.0, 2.0, 2.0]), 1.0);
}

/// Construct coefficients that exceed the combined stability limit. The rejection protects a
/// grid whose separate diffusion coefficient would otherwise look valid.
#[test]
fn rejects_unstable_diffusion_and_decay_together() {
    assert!(ScalarField::new([0.0, 4.0], 5, [40.0, 40.0], 0.15, 0.2).is_err());
}

/// Compare one-axis samples against indices derived from the pinned BioDynaMo
/// implementation, including the floor before division on a fractional grid.
#[test]
fn nearest_node_differs_from_pinned_box_mapping() {
    let field = ScalarField::new([-2.0, 3.0], 5, [0.0, 1.0], 0.0, 0.0).unwrap();
    for (x, nearest, pinned) in [
        (-2.0_f64, 0, 0), // Lower face.
        (-1.375, 1, 0),   // Exact nearest-node midpoint.
        (-0.75, 1, 0),    // Exact nominal grid interval boundary.
        (-0.01, 2, 0),    // Just below the integer coordinate boundary.
        (0.0, 2, 1),      // Exact integer coordinate boundary.
        (0.5, 2, 1),      // Interior node.
        (2.875, 4, 3),    // Interior point mapping to the upper face.
        (3.0, 4, 4),      // Upper face.
    ] {
        assert_eq!(field.node([x, 0.0, 0.0])[2], nearest, "x={x}");
        assert_eq!(((x.floor() + 2.0) / 1.25) as usize, pinned, "x={x}");
    }
}

/// Verify the sealed stencil can update a corner and conserve total represented
/// amount over time with no sources, sinks, or decay.
#[test]
fn zero_flux_conserves_amount_and_keeps_concentrations_nonnegative() {
    let mut field =
        ScalarField::with_boundary([0.0, 4.0], 5, 0.0, FieldBoundary::ZeroFlux, 0.125, 0.0)
            .unwrap();
    field.configure_region(|p| p == [0.0; 3], Some(8.0), 0.0);
    field.advance(None);
    assert_eq!(field.sample([0.0; 3]), 5.0);
    for position in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
        assert_eq!(field.sample(position), 1.0);
    }
    for _ in 0..30 {
        field.advance(None);
        assert!(field.values().iter().all(|&value| value >= 0.0));
        assert!((field.values().iter().sum::<f64>() - 8.0).abs() < 1e-12);
    }
}

/// Keep the lookup shared with deposition while allowing sealed face nodes to exchange.
#[test]
fn zero_flux_face_supports_exchange_sources_and_decay() {
    let mut field =
        ScalarField::with_boundary([0.0, 4.0], 5, 1.0, FieldBoundary::ZeroFlux, 0.0, 0.5).unwrap();
    field.exchange([0.1; 3], 2.0, 3.0);
    assert_eq!(field.sample([0.0; 3]), 3.0);
    field.configure_region(|p| p == [0.0; 3], None, 1.0);
    field.advance(None);
    assert_eq!(field.sample([0.0; 3]), 2.0);
    assert_eq!(field.sample([4.0; 3]), 0.5);
}

/// Verify the physical axis order and stencil against a linear concentration
/// function whose derivatives are the same at interior and face nodes.
#[test]
fn linear_and_flat_gradients_match_at_faces_and_interior() {
    let mut field =
        ScalarField::with_boundary([0.0, 4.0], 3, 0.0, FieldBoundary::ZeroFlux, 0.0, 0.0).unwrap();
    assert_eq!(field.gradient([2.0; 3]), [0.0; 3]);
    for x in [0.0, 2.0, 4.0] {
        for y in [0.0, 2.0, 4.0] {
            for z in [0.0, 2.0, 4.0] {
                field.configure_region(|p| p == [x, y, z], Some(x + 2.0 * y + 3.0 * z), 0.0);
            }
        }
    }
    for position in [[2.0; 3], [0.0; 3], [4.0; 3], [0.0, 2.0, 4.0]] {
        assert_eq!(field.gradient(position), [1.0, 2.0, 3.0]);
    }
}

/// Check that invalid initial and fixed-face concentrations yield distinct
/// machine-readable failures and include the offending value.
#[test]
fn field_concentration_errors_identify_the_input() {
    use crate::diagnostic::{Diagnostic, DiagnosticCode};

    for (initial, boundary, code) in [
        (-1.0, 0.0, DiagnosticCode::InvalidInitialConcentration),
        (0.0, -1.0, DiagnosticCode::InvalidBoundaryConcentration),
    ] {
        let error = ScalarField::new([0.0, 2.0], 3, [initial, boundary], 0.0, 0.0)
            .err()
            .expect("negative concentration must fail");
        assert_eq!(error.downcast_ref::<Diagnostic>().unwrap().code, code);
        assert!(
            error
                .to_string()
                .starts_with(&format!("[ERROR] [{}]", code.as_str()))
        );
        assert!(error.to_string().contains("-1 µM"));
    }
}

/// Compare bit patterns after nonuniform transport on writable and fixed faces.
#[test]
fn field_slabs_preserve_the_reference_stencil() {
    for boundary in [
        FieldBoundary::ZeroFlux,
        FieldBoundary::FixedConcentration(8.0),
    ] {
        // An off-axis region produces a distinguishable value on each lattice axis.
        let initialize = || {
            let mut grid =
                ScalarField::with_boundary([0.0, 18.0], 19, 1.0, boundary, 0.1, 0.01).unwrap();
            grid.configure_region(|[x, y, z]| x < 6.0 && y > 9.0 && z < 11.0, Some(4.5), 0.125);
            grid
        };
        let mut reference = initialize();
        for _ in 0..8 {
            reference.advance(None);
        }
        for workers in [2, 4] {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(workers)
                .build()
                .unwrap();
            let mut parallel = initialize();
            for _ in 0..8 {
                parallel.advance(Some(&pool));
            }
            assert!(
                reference
                    .values()
                    .iter()
                    .zip(parallel.values())
                    .all(|(left, right)| left.to_bits() == right.to_bits())
            );
        }
    }
}

/// Compare every face and interior node against a direct coordinate stencil.
/// The nonuniform field makes an offset or change in rounding visible in the bits.
#[test]
fn contiguous_transport_uses_the_reference_stencil_at_every_node() {
    let side = 5;
    let diffusion = 0.1;
    let decay = 0.01;
    for boundary in [
        FieldBoundary::ZeroFlux,
        FieldBoundary::FixedConcentration(8.0),
    ] {
        let mut grid =
            ScalarField::with_boundary([0.0, 4.0], side, 2.0, boundary, diffusion, decay).unwrap();
        // A slanted region distinguishes the three axes and crosses sealed faces.
        grid.configure_region(|[x, y, z]| x + 2.0 * y > z + 3.0, Some(3.7), 0.0);
        let old = grid.values().to_vec();
        let last = side - 1;
        let read = |x, y, z| old[(z * (last + 1) + y) * (last + 1) + x];
        grid.advance(None);
        for z in 0..=last {
            for y in 0..=last {
                for x in 0..=last {
                    let center = read(x, y, z);
                    let face = [x, y, z].into_iter().any(|axis| axis == 0 || axis == last);
                    let expected =
                        if matches!(boundary, FieldBoundary::FixedConcentration(_)) && face {
                            center
                        } else {
                            let neighbors = [
                                read(x.saturating_sub(1), y, z),
                                read((x + 1).min(last), y, z),
                                read(x, y.saturating_sub(1), z),
                                read(x, (y + 1).min(last), z),
                                read(x, y, z.saturating_sub(1)),
                                read(x, y, (z + 1).min(last)),
                            ];
                            let [first, rest @ ..] = neighbors;
                            let laplacian = rest
                                .into_iter()
                                .fold(first - center, |sum, value| sum + (value - center));
                            (center + diffusion * laplacian - decay * center).max(0.0)
                        };
                    assert_eq!(
                        grid.values[(z, y, x)].to_bits(),
                        expected.to_bits(),
                        "mismatch at ({x}, {y}, {z})"
                    );
                }
            }
        }
    }
}
