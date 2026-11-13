//! Exercises model loading and validation through the API shared by both entry points.

use somasim_model::{Model, Sources};
use somasim_validator::validate;

/// Load the checked-in spheroid model as a known-good starting point. Mutation tests change
/// one part at a time so failures can be tied to the targeted constraint.
fn example() -> Sources {
    Sources {
        environment: include_str!("../../../models/tumor-spheroid/environment.yaml").into(),
        cells: include_str!("../../../models/tumor-spheroid/cells.yaml").into(),
        experiment: include_str!("../../../models/tumor-spheroid/experiment.yaml").into(),
    }
}

/// Validate the baseline spheroid and inspect its configuration. This protects the established
/// two-condition workflow against validation changes.
#[test]
fn accepts_the_two_spheroid_conditions() {
    let model = validate(Model::parse(&example()).unwrap()).unwrap();
    assert_eq!(model.cells.populations[0].count, 1000);
    assert_eq!(model.experiment.conditions.len(), 2);
}

/// Supply a population whose type is absent from the model. The failure should identify the
/// unresolved reference before runtime can index population rules.
#[test]
fn rejects_unknown_cell_references() {
    let mut sources = example();
    sources.cells = sources
        .cells
        .replace("cell_type: tumor", "cell_type: missing");
    let error = validate(Model::parse(&sources).unwrap()).unwrap_err();
    assert!(error.to_string().contains("populations[0].cell_type"));
}

/// Pass an unsupported YAML behavior key to parsing. A strict parse prevents misspelled rules
/// from silently changing the simulation.
#[test]
fn rejects_unknown_behavior_fields() {
    let mut sources = example();
    sources.cells = sources.cells.replace("movement_um:", "chemotaxis:");
    let error = Model::parse(&sources).unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains("cells.yaml") && message.contains("chemotaxis"));
}

/// Use an excessive diffusion coefficient in an otherwise valid model. The validator must
/// reject it before field allocation or stepping.
#[test]
fn rejects_unstable_diffusion() {
    let mut sources = example();
    sources.environment = sources
        .environment
        .replace("diffusion_um2_per_min: 20", "diffusion_um2_per_min: 10000");
    let error = validate(Model::parse(&sources).unwrap()).unwrap_err();
    assert!(error.to_string().contains("diffusion_um2_per_min"));
}

/// Set diffusion exactly at the engine’s strict limit. This catches disagreement between model
/// acceptance and the field constructor.
#[test]
fn rejects_diffusion_at_the_engines_strict_stability_limit() {
    let mut sources = example();
    sources.environment = sources
        .environment
        .replace("[-100, 100]", "[-3, 3]")
        .replace("resolution: 18", "resolution: 3")
        .replace("diffusion_um2_per_min: 20", "diffusion_um2_per_min: 1.5")
        .replace("decay_per_min: 0.005", "decay_per_min: 0");
    sources.cells = sources
        .cells
        .replace("diameter_um: 8", "diameter_um: 4")
        .replace("diameter_um: 7", "diameter_um: 4")
        .replace("divide_at_um: 10", "divide_at_um: 5")
        .replace("radius_um: 10", "radius_um: 2")
        .replace("radius_um: 48", "radius_um: 2")
        .replace("radius_um: 68", "radius_um: 2");
    let error = validate(Model::parse(&sources).unwrap()).unwrap_err();
    assert!(error.to_string().contains("diffusion_um2_per_min"));
}

/// Break field references and condition coverage in separate cases. Every rule and active
/// supply must resolve before the engine uses declaration slots.
#[test]
fn rejects_unknown_field_rules_and_missing_condition_supplies() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/engine/signaling");
    let mut sources = Sources::read(&fixture).unwrap();
    sources.cells = sources.cells.replace("field: cue", "field: unknown");
    let error = validate(Model::parse(&sources).unwrap()).unwrap_err();
    assert!(error.to_string().contains("unknown field unknown"));

    let mut sources = Sources::read(&fixture).unwrap();
    sources.experiment = sources.experiment.replace("nutrient:", "unknown:");
    let error = validate(Model::parse(&sources).unwrap()).unwrap_err();
    assert!(error.to_string().contains("missing nutrient"));
}

/// Accept a tangent founder envelope, then reject unresolved names and a protruding seed. The
/// pair of cases distinguishes closed containment from an unchecked center-only test.
#[test]
fn rejects_invalid_region_references_and_seed_geometry() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/engine/regional-fields");
    let sources = Sources::read(&fixture).unwrap();
    // The seed radius plus the founder radius is exactly the region radius.
    let tangent = Sources {
        cells: sources.cells.replace("radius_um: 0", "radius_um: 3.5"),
        environment: sources.environment.clone(),
        experiment: sources.experiment.clone(),
    };
    validate(Model::parse(&tangent).unwrap()).unwrap();
    for (cells, experiment, expected) in [
        (
            sources.cells.replace("region: niche", "region: unknown"),
            sources.experiment.clone(),
            "unknown region unknown",
        ),
        (
            sources.cells.replace("radius_um: 0", "radius_um: 4"),
            sources.experiment.clone(),
            "seeded sphere plus cell radius",
        ),
        (
            sources.cells.clone(),
            sources
                .experiment
                .replace("region: niche", "region: unknown"),
            "regions[unknown]: unknown region",
        ),
    ] {
        let input = Sources {
            environment: sources.environment.clone(),
            cells,
            experiment,
        };
        let error = validate(Model::parse(&input).unwrap()).unwrap_err();
        assert!(error.to_string().contains(expected), "{error}");
    }
}

/// Supply ambiguous rate units or an amount conversion outside the supported numeric range.
/// Validation must reject both before the runtime constructs per-step exchange rules.
#[test]
fn rejects_ambiguous_or_unrepresentable_field_exchange_rates() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/engine/signaling");
    for (replacement, expected) in [
        (
            "secrete_um_per_min: 0, secrete_fmol_per_min: 0.001",
            "use only one of secrete_um_per_min and secrete_fmol_per_min",
        ),
        (
            "secrete_fmol_per_min: -1",
            "secrete_fmol_per_min: expected a finite value",
        ),
        (
            "secrete_fmol_per_min: 1e308",
            "exchange per step must be finite after unit conversion",
        ),
    ] {
        let mut sources = Sources::read(&fixture).unwrap();
        sources.cells = sources.cells.replace("secrete_um_per_min: 2", replacement);
        let error = validate(Model::parse(&sources).unwrap()).unwrap_err();
        assert!(error.to_string().contains(expected), "{error:#}");
    }
}

/// Reject unsupported preset versions and unsafe coefficients before a simulation starts.
///
/// # Panics
/// Panics if invalid settings are accepted or the error lacks the relevant setting.
#[test]
fn rejects_invalid_spherical_presets_and_overrides() {
    for (override_yaml, expected) in [
        ("preset: unknown-v2", "unknown spherical mechanics preset"),
        (
            "interaction_margin_um: -1",
            "spherical_mechanics.interaction_margin_um",
        ),
        ("repulsion: .inf", "spherical_mechanics.repulsion"),
        ("attraction: 1e13", "spherical_mechanics.attraction"),
    ] {
        let mut sources = example();
        sources.experiment.push_str(&format!(
            "\nspherical_mechanics: {{adherence: 0, max_displacement_um: 0.25, {override_yaml}}}\n"
        ));
        let error = validate(Model::parse(&sources).unwrap()).unwrap_err();
        assert!(error.to_string().contains(expected), "{error}");
    }
}
