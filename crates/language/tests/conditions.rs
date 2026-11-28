//! Check that condition shorthand lowers to ordinary resolved supplies and placement.

use somasim_language::parse_model;

/// Resolve a child before its parent and preserve inherited field properties and region order.
#[test]
fn inherits_and_overrides_only_authored_values() {
    let source = include_str!("../../../tests/fixtures/language/boundary-policies.soma")
        .replace(
            "CELL cell:",
            "    Region far = Box:\n        Min = [3, 3, 3] um\n        Max = [4, 4, 4] um\n\nCELL cell:",
        )
        .replace(
            "CONDITION standard:",
            "CONDITION alternate EXTENDS standard:\n    For fixed:\n        In corner:\n            Source = 2 uM/min\n    SeedPopulation founder:\n        Radius = 0.1 um\n\nCONDITION standard:",
        )
        .replace("In corner:\n            Initial = 8 uM", "In [corner, far]:\n            Initial = 8 uM")
        + "    SeedPopulation founder:\n        Center = [1, 1, 1] um\n";
    let model = parse_model(&source).unwrap();
    let [child, parent] = model.experiment.conditions.as_slice() else {
        panic!("expected child and parent in source order");
    };
    assert_eq!(child.id, "alternate");
    let supply = &child.fields.as_ref().unwrap()["fixed"];
    assert_eq!(supply.boundary_um, Some(10.0));
    assert_eq!(supply.initial_um, 0.0);
    assert_eq!(supply.regions[0].region, "corner");
    assert_eq!(supply.regions[0].initial_um, Some(8.0));
    assert_eq!(supply.regions[0].source_um_per_min, 2.0);
    assert_eq!(supply.regions[1].region, "far");
    assert_eq!(
        parent.fields.as_ref().unwrap()["fixed"].regions[0].source_um_per_min,
        0.0
    );
    assert_eq!(child.seed_overrides["founder"].center_um, Some([1.0; 3]));
    assert_eq!(child.seed_overrides["founder"].radius_um, Some(0.1));
}

/// Keep invalid range lists and ancestor references attached to their authored blocks.
#[test]
fn diagnoses_invalid_region_lists_and_ancestors() {
    let source = include_str!("../../../tests/fixtures/language/boundary-policies.soma");
    for (from, to, code) in [
        (
            "In corner:",
            "In [corner, corner]:",
            "DUPLICATE_DECLARATION",
        ),
        ("In corner:", "In [corner, missing]:", "UNKNOWN_REFERENCE"),
        ("In corner:", "In []:", "INVALID_NAME"),
        ("In corner:", "In [corner,]:", "INVALID_NAME"),
        (
            "CONDITION standard:",
            "CONDITION standard EXTENDS missing:",
            "UNKNOWN_REFERENCE",
        ),
        (
            "CONDITION standard:",
            "CONDITION standard EXTENDS standard:",
            "INHERITANCE_CYCLE",
        ),
    ] {
        let edited = source.replacen(from, to, 1);
        let error = parse_model(&edited).unwrap_err();
        assert_eq!(error.code, code, "{edited}");
        assert_eq!(&edited[error.span], to);
    }
}

/// Reject a duplicate across different supply headings and retain the first heading span.
#[test]
fn diagnoses_a_region_repeated_across_blocks() {
    let source = include_str!("../../../tests/fixtures/language/boundary-policies.soma").replacen(
        "In corner:\n            Initial = 8 uM",
        "In [corner]:\n            Initial = 8 uM\n        In corner:\n            Source = 1 uM/min",
        1,
    );
    let error = parse_model(&source).unwrap_err();
    assert_eq!(error.code, "DUPLICATE_DECLARATION");
    assert_eq!(&source[error.span], "In corner:");
    assert_eq!(&source[error.related[0].span.clone()], "In [corner]:");
}
