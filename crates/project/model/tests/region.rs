//! Analytic fixtures for closed region boundaries.

use somasim_model::Region;

/// Check the same tangent and protruding positions for box and sphere regions. The test pins
/// the boundary contract shared by field-node selection and founder containment.
#[test]
fn closed_regions_accept_tangency_and_reject_protrusion() {
    let regions = [
        Region::Box {
            name: "box".into(),
            min_um: [-4.0; 3],
            max_um: [4.0; 3],
        },
        Region::Sphere {
            name: "sphere".into(),
            center_um: [0.0; 3],
            radius_um: 4.0,
        },
    ];
    for region in regions {
        assert!(region.fits_domain([-4.0, 4.0]));
        assert!(!region.fits_domain([-4.0, 3.99]));
        assert!(region.contains_point([4.0, 0.0, 0.0]));
        assert!(!region.contains_point([4.01, 0.0, 0.0]));
        assert!(region.contains_sphere([3.0, 0.0, 0.0], 1.0));
        assert!(!region.contains_sphere([3.01, 0.0, 0.0], 1.0));
        assert!(!region.contains_sphere([0.0; 3], 4.01));
    }
}
