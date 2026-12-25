//! Verify a failing authored observation discards planned state and exchange writes.

use somasim_core::{FieldBoundary, Population, ScalarField, World, diagnostic::DiagnosticCode};
use somasim_model::rules::{
    Action, AgentKind, AgentType, BinaryOp, Dimension, Expr, Rule, RuleProgram, StateSlot,
    Statement, Value, ValueType,
};

#[test]
fn failed_authored_transition_preserves_the_completed_world_on_retry() {
    let population = Population {
        count: 1,
        center_um: [0.0; 3],
        radius_um: 0.0,
        diameter_um: 1.0,
        movement_um: 0.1,
        growth_um3_per_step: 0.0,
        divide_at_um: None,
        division: None,
        chemotaxis: None,
        field_rules: Vec::new(),
        interaction: None,
    };
    let field =
        ScalarField::with_boundary([-1.0, 1.0], 3, 1.0, FieldBoundary::ZeroFlux, 0.0, 0.0).unwrap();
    let scalar = |value| Expr::Literal(Value::Scalar(value));
    let program = RuleProgram {
        types: vec![AgentType {
            id: "tracer".into(),
            parent: None,
            kind: AgentKind::Cell,
            is_abstract: false,
            state: vec![StateSlot {
                name: "zero".into(),
                value_type: ValueType::Scalar(Dimension::SCALAR),
                initial: Value::Scalar(0.0),
            }],
            field_hazards: Vec::new(),
            division_transition: None,
            interaction: None,
            rules: vec![
                Rule {
                    name: "plan_write".into(),
                    event: None,
                    observations: Vec::new(),
                    statements: vec![
                        Statement::Chance(
                            scalar(1.0),
                            vec![Statement::Action(Action::ReleaseField {
                                amount: scalar(1e-6),
                                field: 0,
                            })],
                        ),
                        Statement::Action(Action::Set {
                            slot: 0,
                            value: scalar(1.0),
                        }),
                    ],
                },
                Rule {
                    name: "invalid_observation".into(),
                    event: None,
                    observations: vec![Expr::Binary(
                        BinaryOp::Divide,
                        Box::new(scalar(1.0)),
                        Box::new(Expr::State(0)),
                    )],
                    statements: Vec::new(),
                },
            ],
        }],
        ..RuleProgram::default()
    };
    let mut world =
        World::from_resolved([-1.0, 1.0], 42, 1.0, &[population], vec![Some(field)], None)
            .unwrap()
            .with_authored(program, vec![0], vec![None], vec![1.0], 1, 1.0)
            .unwrap();
    let before = world.cell(1).unwrap().position_um;
    for _ in 0..2 {
        let error = world.step().unwrap_err();
        assert!(format!("{error:#}").contains(DiagnosticCode::InvalidRuleValue.as_str()));
        assert_eq!(world.step_index(), 0);
        assert_eq!(world.cell(1).unwrap().position_um, before);
        assert_eq!(world.agent_state(1), Some([Value::Scalar(0.0)].as_slice()));
        assert!(
            world.fields()[0]
                .as_ref()
                .unwrap()
                .values()
                .iter()
                .all(|&value| value == 1.0)
        );
    }
}
