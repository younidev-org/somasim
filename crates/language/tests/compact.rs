//! Compact source forms must lower to the same executable model as longhand.
use somasim_language::parse_model;

const FOUNDER: &str = include_str!("../examples/founder.soma");

fn equivalent(short: &str, long: &str) {
    // Include rule trees and declaration order, which are not part of a serialized summary.
    assert_eq!(
        format!("{:#?}", parse_model(short).unwrap()),
        format!("{:#?}", parse_model(long).unwrap())
    );
}

#[test]
fn shared_fields_groups_and_initial_values_preserve_order() {
    let source = FOUNDER.replace("    Field oxygen:\n        Resolution = 5\n        Diffusion = 0 um2/min\n        Decay = 0 1/min\n        Boundary = @FixedConcentration", r#"    Fields:
        Resolution = 5
        Diffusion = 0 um2/min
        Boundary = @ZeroFlux
        oxygen:
            Boundary = @FixedConcentration
            Decay = 0 1/min
        [red, blue]:
            Decay = 0 1/min"#)
        .replace("POPULATION colony", "POPULATION [colony, second]")
        .replace("    For oxygen:\n        Initial = 40 uM", "    Initial:\n        oxygen = 40 uM\n        [red, blue] = 0 uM\n    For oxygen:");
    let population = FOUNDER
        .split("POPULATION")
        .nth(1)
        .unwrap()
        .split("EXPERIMENT")
        .next()
        .unwrap();
    let mut expanded = FOUNDER.replace(
        "EXPERIMENT:",
        &format!(
            "POPULATION{}EXPERIMENT:",
            population.replace("colony", "second")
        ),
    );
    for id in ["red", "blue"] {
        expanded = expanded.replace("CELL founder:", &format!("    Field {id}:\n        Resolution = 5\n        Diffusion = 0 um2/min\n        Decay = 0 1/min\n        Boundary = @ZeroFlux\nCELL founder:"))
            .replace("MEASUREMENTS:", &format!("    For {id}:\n        Initial = 0 uM\nMEASUREMENTS:"));
    }
    equivalent(&source, &expanded);
    assert!(parse_model(&source.replace("[red, blue] =", "[red, red] =")).is_err());
    assert!(parse_model(&source.replace("colony, second", "colony, colony")).is_err());
    assert!(parse_model(&source.replace("red, blue", "red, ")).is_err());
}

#[test]
fn helpers_preserve_dimensions_precedence_and_lexical_scope() {
    let functions = "FUNCTION twice(x):\n    return x + x\nFUNCTION half(x):\n    return x / 2\nPARAMETERS:\n    x = 1 min\n";
    let source = format!(
        "{functions}{}",
        FOUNDER
            .replace(
                "Diameter = 8 um",
                "Diameter = twice(half(\n        6 um # original unit\n        + 2 um\n    ))"
            )
            .replace("TimeStep = 1 min", "TimeStep = x")
    );
    equivalent(&source, FOUNDER);
    for invalid in [
        "twice(1 min)",
        "twice()",
        "twice(1 um, 2 um)",
        "unknown(8 um)",
    ] {
        assert!(
            parse_model(&format!("{functions}{}", FOUNDER.replace("8 um", invalid))).is_err(),
            "{invalid}"
        );
    }
    assert_eq!(
        parse_model(&source.replace("return x + x", "return twice(x)"))
            .unwrap_err()
            .code,
        "FUNCTION_DEPTH"
    );
    assert!(parse_model(&source.replace("return x + x", "return x + 1 min")).is_err());
}

#[test]
fn dotted_access_and_helpers_compile_to_standard_rule_slots() {
    let source = FOUNDER.replace(
        "CELL founder:",
        r#"FUNCTION saturation(x, k):
    return x / (k + x)
CELL founder:
    State:
        level = 0
    Rule sense:
        self.level = self.level
                   + saturation(field.oxygen, 2 uM)"#,
    );
    equivalent(
        &source,
        &source.replace(
            "self.level = self.level\n                   + saturation(field.oxygen, 2 uM)",
            "Set State(level) = State(level) + Field(oxygen) / (2 uM + Field(oxygen))",
        ),
    );
    assert!(parse_model(&source.replace("field.oxygen", "field.missing")).is_err());
    assert!(parse_model(&source.replace("self.level", "self.missing")).is_err());
    assert!(parse_model(&source.replace("return x / (k + x)", "return self.level")).is_err());
}

#[test]
fn products_generate_only_the_requested_conditions_and_reject_conflicts() {
    let source = FOUNDER.replace(
        "EXPERIMENT:",
        r#"FACTOR supply:
    low:
        oxygen = 2 uM
    normal:
        Default
FACTOR layout:
    center:
        Default
    offset:
        SeedPopulation colony:
            Center = [1, 0, 0] um
EXPERIMENT:
    Combine = layout * supply"#,
    );
    let long = FOUNDER
        .replace("CONDITION standard:", "CONDITION center_low:")
        .replace("Initial = 40 uM", "Initial = 2 uM")
        .replace(
            "MEASUREMENTS:",
            r#"CONDITION center_normal EXTENDS center_low:
    For oxygen:
        Initial = 40 uM
CONDITION offset_low EXTENDS center_low:
    SeedPopulation colony:
        Center = [1, 0, 0] um
CONDITION offset_normal EXTENDS center_normal:
    SeedPopulation colony:
        Center = [1, 0, 0] um
MEASUREMENTS:"#,
        );
    equivalent(&source, &long);
    for invalid in [
        "layout",
        "layout * missing",
        "layout * layout",
        "layout * supply * supply",
    ] {
        assert!(parse_model(&source.replace("layout * supply", invalid)).is_err());
    }
    assert!(
        parse_model(&source.replace("center:\n        Default", "center:\n        oxygen = 1 uM"))
            .is_err()
    );
}
