//! Exercise both public language entry points and their source diagnostics.
//!
//! Small header fixtures isolate version selection. Mutations of the standalone
//! founder keep the rest of the source valid so each failure identifies the
//! intended layout, unit, or lowering boundary.

// Use the same reader and categories that a source adapter sees.
use somasim_language::{VersionErrorKind, read_version};

/// Check that leading and interleaved trivia leave the body slice intact.
///
/// # Returns
/// Completes when the returned byte offset starts exactly after the semicolon.
///
/// # Panics
/// Panics if the header is rejected or the offset changes the body slice.
// Exercise the public success path with multibyte source before the header.
#[test]
fn accepts_the_v1_header_and_leaves_the_body_for_the_parser() {
    // A Unicode comment distinguishes byte offsets from character indices.
    let source = "# µm model\n language # version\n 1 ;\nenvironment {}";
    // Accept trivia around the keyword, version, and terminator.
    let body = read_version(source).unwrap();
    // Preserve the newline so a later parser can account for it in source locations.
    assert_eq!(&source[body..], "\nenvironment {}");
}

/// Check that a complete unsupported header takes precedence over invalid body syntax.
///
/// # Returns
/// Completes when each error labels the original version and gives recovery guidance.
///
/// # Panics
/// Panics if a version is accepted or the category, location, or message is wrong.
// Exercise both representable versions and a digit sequence beyond the integer width.
#[test]
fn rejects_unknown_versions_before_reading_the_body() {
    // Include zero, a newer version, and a version too wide for u32.
    for version in ["0", "2", "999999999999999999999999"] {
        // The body is invalid even though the version header is complete.
        let source = format!("# µm\nlanguage {version}; invalid body {{");
        // The reader must stop before attempting to interpret the body.
        let error = read_version(&source).unwrap_err();
        // Distinguish lack of support from incomplete authoring.
        assert_eq!(error.kind, VersionErrorKind::Unsupported);
        // Label the entire original number even when it cannot fit in u32.
        assert_eq!(&source[error.span.clone()], version);
        // Use the same recovery text shown by callers through Display.
        let message = error.to_string();
        // Tell the author which version was encountered.
        assert!(message.contains(version));
        // Tell the author which source version the current build reads.
        assert!(message.contains("language 1;"));
        // Include migration as a recovery path.
        assert!(message.contains("converter"));
    }
}

/// Check the distinction between a missing header and malformed header syntax.
///
/// # Returns
/// Completes when all invalid inputs have a category, a sliceable range, and
/// guidance showing the supported header form.
///
/// # Panics
/// Panics if an input is accepted or any diagnostic expectation fails.
// Exercise the incomplete and invalid forms likely to occur during editing.
#[test]
fn diagnoses_missing_and_malformed_headers() {
    // Cover empty input, longer tokens, noncanonical numbers, and missing terminators.
    for (source, kind) in [
        // EOF before any keyword is a missing header.
        ("", VersionErrorKind::Missing),
        // Skip the leading comment before deciding that the header is absent.
        ("# no header\nenvironment {}", VersionErrorKind::Missing),
        // A recognized prefix inside a longer name does not count as a keyword.
        ("languages 1;", VersionErrorKind::Missing),
        // The keyword needs a separator before its version.
        ("language1;", VersionErrorKind::Missing),
        // A complete keyword at EOF has already introduced a header.
        ("language", VersionErrorKind::Malformed),
        // A terminator without version digits cannot complete the header.
        ("language ;", VersionErrorKind::Malformed),
        // Leading zeros would give one version multiple spellings.
        ("language 01;", VersionErrorKind::Malformed),
        // The header accepts an unsigned digit token without a sign.
        ("language +1;", VersionErrorKind::Malformed),
        // A decimal suffix must fail at the terminator check.
        ("language 1.0;", VersionErrorKind::Malformed),
        // A supported version still requires a terminator.
        ("language 1", VersionErrorKind::Malformed),
        // Finish syntax validation before deciding whether a version is supported.
        ("language 2", VersionErrorKind::Malformed),
    ] {
        // Every input is invalid even without a declaration body.
        let error = read_version(source).unwrap_err();
        // Include the exact input in failures so the broken syntax case is identifiable.
        assert_eq!(error.kind, kind, "{source}");
        // Allow an empty EOF span while requiring valid UTF-8 slice boundaries.
        assert!(source.get(error.span.clone()).is_some(), "{source}");
        // Missing and malformed cases both show the correct v1 header form.
        assert!(error.to_string().contains("language 1;"), "{source}");
    }
}

/// Check that a legacy document still exposes its body after the header.
///
/// # Returns
/// Completes when the returned offset preserves the fixture's entire body.
///
/// # Panics
/// Panics if the reader rejects the legacy fixture or returns the wrong offset.
// Keep a regression case tied to the checked-in historical fixture.
#[test]
fn reads_the_legacy_header_fixture() {
    // Retain the original fixture as a compatibility example.
    let source = include_str!("../../../tests/fixtures/language/valid.soma");
    // Stop at the header even though the following body uses historical syntax.
    let body = read_version(source).unwrap();
    // Preserve both line endings for source locations in any caller that reads the body.
    assert_eq!(&source[body..], "\nenvironment {}\n");
}

/// Check that multiline lists and a multibyte comment preserve literal values
/// and leave later source diagnostics at the original UTF-8 byte locations.
///
/// # Returns
/// Completes when the equivalent quantities lower and the invalid unit is labeled precisely.
///
/// # Panics
/// Panics if normalization changes a value or shifts the diagnostic away from the unit.
// Test the public standalone parser with a meaningful layout edit.
#[test]
fn headerless_source_preserves_layout_and_unicode_spans() {
    // Start with the runnable example so the edit is the only source of new behavior.
    let original = include_str!("../examples/founder.soma");
    // Change presentation and unit spelling while preserving the model.
    let source = original
        // Indent list continuations independently and put a multibyte comment before the value span.
        .replace("[-80, 80] um", "[\n -80, # µm\n 80\n ] um")
        // Use an attached unit to exercise numeric-prefix recognition.
        .replace("8 um", "8000nm");
    // The same typed model should be available from the rewritten source.
    let model = somasim_language::parse_model(&source).unwrap();
    // The multiline value preserves both signed domain walls.
    assert_eq!(model.environment.bounds_um, [-80, 80]);
    // The equivalent diameter is converted back to micrometers.
    assert_eq!(model.cells.types[0].diameter_um, 8.0);

    // Replace length with concentration while preserving character count and layout.
    let broken = source.replace("8000nm", "8000nM");
    // The grammar accepts this literal shape, so lowering must reject the dimension.
    let error = somasim_language::parse_model(&broken).unwrap_err();
    // Keep unit mismatch distinct from unrecognized indentation or syntax.
    assert_eq!(error.code, "INVALID_UNIT");
    // Slice the original source to verify the earlier comment did not displace the span.
    assert_eq!(&broken[error.span], "8000nM");
}

/// Check partial input, ambiguous duplicate declarations, and unsupported
/// behaviors through the same standalone parser exposed to the runtime.
///
/// # Returns
/// Completes when each invalid source produces its expected code and a sliceable span.
///
/// # Panics
/// Panics if any case is accepted or its diagnostic has the wrong category or range.
// Exercise failures from layout scanning, structural parsing, and typed lowering together.
#[test]
fn standalone_lowering_reports_unimplemented_and_malformed_source() {
    // Reuse a valid baseline for the failures that depend on semantic context.
    let original = include_str!("../examples/founder.soma");
    // Pair each input with the earliest layer that should reject it.
    let variants = [
        // EOF immediately after a header leaves its indented body missing.
        ("ENVIRONMENT:\n".to_owned(), "EMPTY_BLOCK"),
        // A tab cannot establish a block's space-based indentation.
        (
            // Keep the property itself valid to isolate the layout failure.
            "ENVIRONMENT:\n\tBounds = [-80, 80] um".to_owned(),
            // The lexer must carry the ambiguous indentation as a source error.
            "INVALID_INDENT",
        ),
        // Unclosed brackets must fail before they absorb later declarations.
        (
            // Drop only the closing bracket from the valid bounds expression.
            original.replace("[-80, 80]", "[-80, 80"),
            // The parser never receives a complete logical line for these bounds.
            "UNMATCHED_BRACKET",
        ),
        // An otherwise valid cell cannot declare the same property twice.
        (
            // Duplicate an existing value without introducing a competing unit or type.
            original.replace("    Growth = 16", "    Diameter = 8 um\n    Growth = 16"),
            // Lowering must reject duplicate declarations instead of settling on one.
            "DUPLICATE_PROPERTY",
        ),
        // A well-formed block can describe a feature outside the executable subset.
        (
            // Insert physical mechanics settings into an otherwise valid experiment.
            original.replace(
                // Keep the original seed as the anchor for the insertion.
                "    Seed = 42",
                // Add the unsupported block before the unchanged seed.
                "    SphericalMechanics:\n        Repulsion = 2 nN/um\n    Seed = 42",
            ),
            // Tell the author the block cannot run instead of silently dropping it.
            "UNSUPPORTED_CONSTRUCT",
        ),
    ];
    // Run all cases through the same public entry point as the runtime.
    for (source, code) in variants {
        // No partial model should escape from a rejected source.
        let diagnostic = somasim_language::parse_model(&source).unwrap_err();
        // Include the failing fixture text so changes can be traced to the affected layer.
        assert_eq!(diagnostic.code, code, "{source}");
        // Ranges may be empty at EOF but must always belong to the UTF-8 buffer.
        assert!(source.get(diagnostic.span).is_some());
    }
}

/// Check recovery inside a declaration, at a malformed dedent, and across a
/// top-level boundary. Children of failed statements cannot create extra errors.
///
/// # Returns
/// Completes when only the independent failures are reported in source order.
///
/// # Panics
/// Panics if the invalid document lowers, a failed subtree is traversed, or
/// recovery misses a sibling or later declaration.
// Protect the parser's recovery boundary independently of CLI formatting.
#[test]
fn structural_recovery_skips_failed_subtrees_and_keeps_later_errors() {
    // Put a second malformed assignment inside the first failure's unusable scope.
    let source = "EXPERIMENT:\n    TimeStep =\n        Steps =\n    SnapshotInterval =\n  Threads =\n    Seed =\nCELL founder:\n";
    // An incomplete tree must not be lowered into an executable model.
    let diagnostics = somasim_language::parse_model_with_diagnostics(source).unwrap_err();
    // Only include independent failures and verify each span against the authored text.
    let reported: Vec<_> = diagnostics
        .into_iter()
        // Match the diagnostic kind and its primary source line together.
        .map(|diagnostic| (diagnostic.code, &source[diagnostic.span]))
        // Preserve source order for comparison.
        .collect();
    // Recovery keeps siblings, drops orphaned descendants, and resumes at top-level declarations.
    assert_eq!(
        reported,
        [
            // The malformed assignment invalidates its nested property.
            ("INVALID_PROPERTY", "TimeStep ="),
            // The valid sibling indentation reestablishes the experiment's scope.
            ("INVALID_PROPERTY", "SnapshotInterval ="),
            // A dedent between scopes is reported once and its descendants are ignored.
            ("INVALID_INDENT", "Threads ="),
            // The following declaration is checked even after the bad dedent.
            ("EMPTY_BLOCK", "CELL founder:"),
        ]
    );
}

/// Check that duplicate diagnostics retain both original byte ranges even
/// after a multibyte comment. Compare source locations independently of the CLI.
///
/// # Returns
/// Completes when each conflict has the later header as its primary location
/// and the earlier header as its related location.
///
/// # Panics
/// Panics if a duplicate is accepted or either range fails to select its header.
// Protect the structured locations future editor code will consume.
#[test]
fn duplicate_declarations_retain_primary_and_related_byte_ranges() {
    // Start with a complete model so each mutation isolates one lowering error.
    let founder = include_str!("../examples/founder.soma").replace("# One", "# µm. One");
    // Cover a named declaration, a singleton, and a field rule with alternate spacing.
    for (source, first, duplicate) in [
        (
            founder.replace("POPULATION colony", "POPULATION founder"),
            "CELL founder:",
            "POPULATION founder OF founder:",
        ),
        (
            format!("CONDITION oxygen:\n    For oxygen:\n        Initial = 0 uM\n        Boundary = 0 uM\n\n{founder}"),
            "CONDITION oxygen:",
            "Field oxygen:",
        ),
        (
            founder.replace("CELL founder:", "    Region oxygen = Sphere:\n        Center = [0, 0, 0] um\n        Radius = 1 um\n\nCELL founder:"),
            "Field oxygen:",
            "Region oxygen = Sphere:",
        ),
        (
            // Repeat the type before its population refers to it.
            founder.replace("POPULATION colony", "CELL founder:\n    Diameter = 8 um\n\nPOPULATION colony"),
            // Both declarations use the same header bytes at distinct offsets.
            "CELL founder:",
            "CELL founder:",
        ),
        (
            // Supply a valid body for each header to reach the singleton check.
            founder.replace("EXPERIMENT:", "EXPERIMENT:\n    Seed = 1\n\nEXPERIMENT:"),
            // Both blocks compete for the one experiment slot.
            "EXPERIMENT:",
            "EXPERIMENT:",
        ),
        (
            // Resolve both rule headers to the same field despite their different spacing.
            founder.replace("    Diameter = 8 um", "    Diameter = 8 um\n    FieldRule oxygen:\n        Consume = 0 uM/min\n    FieldRule  oxygen:\n        Consume = 0 uM/min"),
            // Keep the original spellings visible in the two labels.
            "FieldRule oxygen:",
            "FieldRule  oxygen:",
        ),
    ] {
        // Structural parsing succeeds, so lowering must supply a duplicate diagnostic.
        let diagnostics = somasim_language::parse_model_with_diagnostics(&source).unwrap_err();
        // Each fixture contains exactly one independent conflict.
        let [diagnostic] = diagnostics.as_slice() else {
            panic!("expected one diagnostic, got {diagnostics:?}");
        };
        // Named and singleton duplicate checks use the same stable category.
        assert_eq!(diagnostic.code, "DUPLICATE_DECLARATION");
        // Check the byte start and width of the later declaration.
        let later = source.rfind(duplicate).unwrap();
        assert_eq!(diagnostic.span, later..later + duplicate.len());
        // Check that the earlier location is a separate, same-document label.
        let [related] = diagnostic.related.as_slice() else {
            panic!("expected one related location, got {:?}", diagnostic.related);
        };
        // Use the source's UTF-8 byte index so character offsets would fail here.
        let original = source.find(first).unwrap();
        assert_eq!(related.span, original..original + first.len());
        // The label explains which declaration owns the name.
        assert_eq!(related.label, "first declared here");
    }
}

#[test]
fn compiles_forward_parameters_in_founder_configuration() {
    let source = include_str!("../examples/founder.soma");
    let diameter = source
        .lines()
        .find(|line| line.trim().starts_with("Diameter ="))
        .unwrap();
    let (_, initial) = diameter.split_once('=').unwrap();
    let source = format!(
        "PARAMETERS:\n    size = base * 2\n    base = {} / 2\n\n{}",
        initial.trim(),
        source.replace(diameter, "    Diameter = size")
    );
    let baseline = somasim_language::parse_model(include_str!("../examples/founder.soma")).unwrap();
    let parsed = somasim_language::parse_model(&source).unwrap();
    assert_eq!(
        parsed.cells.types[0].diameter_um,
        baseline.cells.types[0].diameter_um
    );
}

#[test]
fn requires_an_existence_guard_for_optional_action_targets() {
    let source = include_str!("../examples/founder.soma");
    let start = source.find("CELL ").unwrap();
    let head = source[start..].lines().next().unwrap();
    let ty = head
        .trim_end_matches(':')
        .split_whitespace()
        .nth(1)
        .unwrap();
    let rule = format!(
        "{head}\n    Rule clean:\n        Observe:\n            selected = Nearest({ty}, 10 um)\n        Remove selected"
    );
    let source = source.replace(head, &rule);
    assert_eq!(
        somasim_language::parse_model(&source).unwrap_err().code,
        "UNGUARDED_TARGET"
    );
    let source = source.replace(
        "        Remove selected",
        "        When selected exists:\n            Remove selected",
    );
    assert!(somasim_language::parse_model(&source).is_ok());
}

/// A child declared first inherits stable state and rule slots from its abstract base.
#[test]
fn resolves_inherited_state_and_explicit_rule_overrides() {
    use somasim_model::rules::{Action, Expr, Lifecycle, Statement, Value};
    let founder = include_str!("../examples/founder.soma");
    let source = founder.replace(
        "CELL founder:",
        "CELL founder EXTENDS sterile:\n    State:\n        reserve = 2 fmol\n    Override Rule reset:\n        On Creation:\n            Set State(reserve) = 3 fmol\n\nCELL sterile:\n    Abstract = true\n    State:\n        reserve = 1 fmol\n        active = true\n    Rule reset:\n        On Creation:\n            Set State(reserve) = 0 fmol\n    Rule retire:\n        When Not State(active):\n            Remove",
    ).replace("    Diameter = 8 um", "    Diameter = 8000 nm")
    .replace("Count colony In Environment", "Count founder In Environment Where State(reserve) >= 1 fmol");
    let model = somasim_language::parse_model(&source).unwrap();
    let child = &model.rules.types[0];
    assert_eq!(child.parent, Some(1));
    assert!(!child.is_abstract);
    assert_eq!(child.state[0].initial, Value::Scalar(2.0));
    assert_eq!(child.state[1].initial, Value::Bool(true));
    assert_eq!(child.rules[0].name, "reset");
    assert_eq!(child.rules[0].event, Some(Lifecycle::Creation));
    assert!(matches!(
        child.rules[0].statements.as_slice(),
        [Statement::Action(Action::Set {
            slot: 0,
            value: Expr::Literal(Value::Scalar(3.0))
        })]
    ));
    assert_eq!(child.rules[1].name, "retire");
    assert!(model.rules.types[1].is_abstract);
    assert_eq!(model.cells.types[0].diameter_um, 8.0);
    assert_eq!(model.measurements.len(), 1);

    let implicit = source.replace("Override Rule reset", "Rule reset");
    assert_eq!(
        somasim_language::parse_model(&implicit).unwrap_err().code,
        "RULE_OVERRIDE"
    );
    let abstract_founder = source.replace("OF founder:", "OF sterile:");
    assert_eq!(
        somasim_language::parse_model(&abstract_founder)
            .unwrap_err()
            .code,
        "ABSTRACT_TYPE"
    );
}

/// Configuration checks both physical dimensions and evaluation context.
#[test]
fn rejects_invalid_parameter_dependencies_and_compiles_compound_units() {
    let founder = include_str!("../examples/founder.soma");
    for (parameters, code) in [
        ("    left = right\n    right = left", "PARAMETER_CYCLE"),
        ("    left = Age", "RUNTIME_EXPRESSION"),
        ("    left = 1 nN", "INVALID_UNIT"),
    ] {
        let source = format!(
            "PARAMETERS:\n{parameters}\n{}",
            founder.replace("8 um", "left")
        );
        assert_eq!(
            somasim_language::parse_model(&source).unwrap_err().code,
            code
        );
    }
    let source = format!(
        "PARAMETERS:\n    concentration = 1 fmol / 1 um3\n    rate = 0.2 1/(uM*min)\n{}",
        founder.replace("40 uM", "concentration").replace(
            "CELL founder:",
            "CELL founder:\n    FieldHazard oxygen:\n        Sensitivity = rate"
        ),
    );
    let model = somasim_language::parse_model(&source).unwrap();
    assert_eq!(
        model.experiment.conditions[0].fields.as_ref().unwrap()["oxygen"].initial_um,
        1e6
    );
    assert_eq!(model.rules.types[0].field_hazards[0].sensitivity, 0.2);
}

/// Preserve numeric spellings and diagnostics across fixed properties and expressions.
#[test]
fn distinguishes_decimal_exponents_from_metric_prefixes() {
    let founder = include_str!("../examples/founder.soma");
    let literal = founder.replace("8 um", "+8.E+0 um");
    let model = somasim_language::parse_model(&literal).unwrap();
    assert_eq!(model.cells.types[0].diameter_um, 8.0);

    let body = founder.replace("8 um", "diameter");
    let expression = format!("PARAMETERS:\n    diameter = 0Em + .8e+1um\n{body}");
    let model = somasim_language::parse_model(&expression).unwrap();
    assert_eq!(model.cells.types[0].diameter_um, 8.0);

    let malformed = format!("PARAMETERS:\n    diameter = 8.E+0 um\n{body}");
    let error = somasim_language::parse_model(&malformed).unwrap_err();
    assert_eq!(error.code, "INVALID_EXPRESSION");
    assert_eq!(error.message, "a decimal point requires following digits");
}

/// Drafts with deep forward chains yield source diagnostics before exhausting the parser stack.
#[test]
fn reports_deep_forward_declaration_chains() {
    let founder = include_str!("../examples/founder.soma");
    // Put each dependency after the reference so the compiler cannot use the cache.
    let mut parameters = String::from("PARAMETERS:\n");
    for index in 0..40 {
        parameters.push_str(&format!("    value-{index} = value-{}\n", index + 1));
    }
    parameters.push_str("    value-40 = 8 um\n");
    let source = format!("{parameters}{founder}");
    let error = somasim_language::parse_model(&source).unwrap_err();
    assert_eq!(error.code, "PARAMETER_DEPTH");
    assert!(source[error.span].starts_with("value-32 ="));

    // Each individual value fits the expression depth cap. Resolving one
    // inside another must still account for the caller's active parentheses.
    let mut nested = String::from("PARAMETERS:\n");
    for index in 0..10 {
        nested.push_str(&format!(
            "    nested-{index} = {}nested-{}{}\n",
            "(".repeat(16),
            index + 1,
            ")".repeat(16),
        ));
    }
    nested.push_str("    nested-10 = 8 um\n");
    let source = format!("{nested}{founder}");
    let error = somasim_language::parse_model(&source).unwrap_err();
    assert_eq!(error.code, "INVALID_EXPRESSION");
    assert!(error.message.contains("nesting"));

    // Resolve descendant headers before their parents to exercise the same
    // bounded-stack contract for inheritance independently of expression parsing.
    let mut inheritance = String::new();
    for index in 0..40 {
        inheritance.push_str(&format!(
            "CELL parent-{index} EXTENDS parent-{}:\n    Abstract = true\n",
            index + 1
        ));
    }
    inheritance.push_str("CELL parent-40:\n    Abstract = true\n    Diameter = 8 um\n");
    let source = format!("{inheritance}{founder}");
    let error = somasim_language::parse_model(&source).unwrap_err();
    assert_eq!(error.code, "INHERITANCE_DEPTH");
    assert!(source[error.span].starts_with("CELL parent-32 "));
}

/// Verify both sides of the expression depth limit on a 2 MiB parser thread.
/// Test grouping and recursive calls because they reserve different operands.
///
/// # Returns
/// Completes when valid expressions fold to the expected concentration and the
/// next nesting level produces a source diagnostic.
///
/// # Panics
/// Panics if the parser thread fails or any expression violates the depth contract.
#[test]
fn preserves_expression_depth_limit_on_a_small_stack() {
    std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(|| {
            let founder = include_str!("../examples/founder.soma");
            // Both nested forms evaluate to 40 µM by construction.
            for (open, close) in [("(", ")"), ("Min(", ", 41 uM)")] {
                for frames in [127, 128] {
                    let expression =
                        format!("{}40 uM{}", open.repeat(frames), close.repeat(frames));
                    let source =
                        founder.replace("Initial = 40 uM", &format!("Initial = {expression}"));
                    let result = somasim_language::parse_model(&source);
                    if frames == 127 {
                        // The leaf occupies the last of the 128 permitted expression frames.
                        let model = result.unwrap();
                        let supply =
                            &model.experiment.conditions[0].fields.as_ref().unwrap()["oxygen"];
                        assert_eq!(supply.initial_um, 40.0);
                    } else {
                        let error = result.unwrap_err();
                        assert_eq!(error.code, "INVALID_EXPRESSION");
                        assert!(error.message.contains("nesting exceeds 128"));
                        assert_eq!(&source[error.span], expression);
                    }
                }
            }
        })
        .unwrap()
        .join()
        .unwrap();
}
