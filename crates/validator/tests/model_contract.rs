//! Check the shared validator using models lowered from authored Soma fixtures.

use somasim_language::parse_model;
use somasim_model::{Model, SphericalMechanics};
use somasim_validator::validate;

const TUMOR: &str = include_str!("../../../tests/fixtures/engine/tumor-spheroid/model.soma");
const SIGNALING: &str = include_str!("../../../tests/fixtures/language/signaling.soma");
const REGIONAL: &str = include_str!("../../../tests/fixtures/language/regional-fields.soma");

/// Check the shared diagnostic for an invalid numerical or model-level setting.
fn rejects(model: Model, expected: &str) {
    let error = validate(model).unwrap_err();
    assert!(format!("{error:#}").contains(expected), "{error:#}");
}

/// Both authored supplies must resolve against the same populations.
#[test]
fn accepts_the_two_spheroid_conditions() {
    let model = validate(parse_model(TUMOR).unwrap()).unwrap();
    assert_eq!(model.cells.populations[0].count, 1000);
    assert_eq!(model.experiment.conditions.len(), 2);
}

/// The validator also protects callers that construct or edit a lowered model directly.
#[test]
fn rejects_unknown_references_and_missing_supply() {
    let mut model = parse_model(TUMOR).unwrap();
    model.cells.populations[0].cell_type = "missing".into();
    rejects(model, "populations[0].cell_type");

    let mut model = parse_model(SIGNALING).unwrap();
    model.cells.types[0].field_rules[0].field = "unknown".into();
    rejects(model, "unknown field unknown");

    let mut model = parse_model(SIGNALING).unwrap();
    let supplies = model.experiment.conditions[0].fields.as_mut().unwrap();
    let supply = supplies.remove("nutrient").unwrap();
    supplies.insert("unknown".into(), supply);
    rejects(model, "missing nutrient");
}

/// Catch an excessive diffusion coefficient and exact equality at the engine's strict limit.
#[test]
fn rejects_unstable_diffusion() {
    let excessive = TUMOR.replace("Diffusion = 20 um2/min", "Diffusion = 10000 um2/min");
    rejects(parse_model(&excessive).unwrap(), "diffusion_um2_per_min");

    let mut model = parse_model(TUMOR).unwrap();
    model.environment.bounds_um = [-3, 3];
    let field = &mut model.environment.fields.as_mut().unwrap()[0];
    field.resolution = 3;
    field.diffusion_um2_per_min = 1.5;
    field.decay_per_min = 0.0;
    rejects(model, "diffusion_um2_per_min");
}

/// Closed containment accepts tangency and rejects protruding seed envelopes.
#[test]
fn rejects_invalid_region_references_and_seed_geometry() {
    let tangent = REGIONAL.replace("Radius = 0 um", "Radius = 3.5 um");
    validate(parse_model(&tangent).unwrap()).unwrap();
    let protruding = REGIONAL.replace("Radius = 0 um", "Radius = 4 um");
    rejects(
        parse_model(&protruding).unwrap(),
        "seeded sphere plus cell radius",
    );

    let mut model = parse_model(REGIONAL).unwrap();
    model.cells.populations[0].region = Some("unknown".into());
    rejects(model, "unknown region unknown");

    let mut model = parse_model(REGIONAL).unwrap();
    model.experiment.conditions[0]
        .fields
        .as_mut()
        .unwrap()
        .get_mut("nutrient")
        .unwrap()
        .regions[0]
        .region = "unknown".into();
    rejects(model, "regions[unknown]: unknown region");
}

/// Protect unit conversion for models assembled in Rust and for rates authored in Soma.
#[test]
fn rejects_ambiguous_or_unrepresentable_field_exchange_rates() {
    let mut ambiguous = parse_model(SIGNALING).unwrap();
    ambiguous.cells.types[0].field_rules[0].secrete_fmol_per_min = Some(0.001);
    rejects(
        ambiguous,
        "use only one of secrete_um_per_min and secrete_fmol_per_min",
    );

    for (rate, expected) in [
        (
            "-1 fmol/min",
            "secrete_fmol_per_min: expected a finite value",
        ),
        (
            "1e308 fmol/min",
            "exchange per step must be finite after unit conversion",
        ),
    ] {
        let source = SIGNALING.replace("Secrete = 2 uM/min", &format!("Secrete = {rate}"));
        rejects(parse_model(&source).unwrap(), expected);
    }
}

/// The typed engine still validates force settings while Soma uses positional contact.
#[test]
fn rejects_invalid_spherical_presets_and_overrides() {
    for (preset, margin, repulsion, attraction, expected) in [
        (
            Some("unknown-v2"),
            1.5,
            2.0,
            1.0,
            "unknown spherical mechanics preset",
        ),
        (
            None,
            -1.0,
            2.0,
            1.0,
            "spherical_mechanics.interaction_margin_um",
        ),
        (None, 1.5, -1.0, 1.0, "spherical_mechanics.repulsion"),
        (None, 1.5, 2.0, 1e13, "spherical_mechanics.attraction"),
    ] {
        let mut model = parse_model(TUMOR).unwrap();
        model.experiment.spherical_mechanics = Some(SphericalMechanics {
            preset: preset.map(str::to_owned),
            interaction_margin_um: Some(margin),
            repulsion: Some(repulsion),
            attraction: Some(attraction),
            adherence: 0.0,
            max_displacement_um: 0.25,
        });
        rejects(model, expected);
    }
}

/// Only a uniquely seeded daughter type can receive transitioned agents.
#[test]
fn checks_authored_division_destination_and_stores() {
    let founder = include_str!("../../language/examples/founder.soma");
    let source = founder.replace(
        "CELL founder:",
        "CELL founder:\n    State:\n        reserve = 10 fmol\n    DivisionTransition:\n        DaughterType = daughter\n        Probability = 1",
    )
    .replace("POPULATION colony", "CELL daughter:\n    Diameter = 5 um\n    State:\n        reserve = 0 fmol\n\nPOPULATION colony");
    rejects(parse_model(&source).unwrap(), "exactly one population");
    let source = source.replace("EXPERIMENT:", "POPULATION daughters OF daughter:\n    Count = 1\n    Center = [10, 0, 0] um\n    Radius = 0 um\n\nEXPERIMENT:");
    validate(parse_model(&source).unwrap()).unwrap();
    rejects(
        parse_model(&source.replace("reserve = 0 fmol", "other = 0 fmol")).unwrap(),
        "drops amount-valued state reserve",
    );
}

/// Directly assembled instructions must respect the compiler's slot contract.
#[test]
fn rejects_invalid_authored_expression_slots() {
    use somasim_model::rules::{Expr, Statement};
    let founder = include_str!("../../language/examples/founder.soma");
    let source = founder.replace(
        "CELL founder:",
        "CELL founder:\n    Rule remove_late:\n        When Age >= 100 min:\n            Remove",
    );
    let mut model = parse_model(&source).unwrap();
    let Statement::When(guard, _) = &mut model.rules.types[0].rules[0].statements[0] else {
        unreachable!();
    };
    *guard = Expr::State(0);
    rejects(
        model,
        "invalid action, guard, or nested stochastic instructions",
    );
}
