//! Compare cached neighbor observations with the reference scan over a frozen generation.

use super::*;
use crate::{PopulationId, math::sphere_volume};
use somasim_model::rules::{AgentKind, AgentType, RuleProgram};

/// Freeze a colony containing ties, a subtype, and a closer contained agent.
/// A larger radius must still work after the first observation narrows the cache.
#[test]
fn indexed_nearest_matches_scan_across_radii_compartments_and_ties() {
    // Keep the interesting geometry small while exceeding the index cutoff.
    let mut cells: Vec<_> = (0..96)
        .map(|id| Cell {
            id,
            position_um: [100.0 + id as f64, 0.0, 0.0],
            volume_um3: sphere_volume(1.0),
            population: PopulationId::from_index(0),
            arrested: false,
        })
        .collect();
    cells[0].position_um = [0.0; 3];
    // The lower ID is on the positive side, which the index can visit last.
    cells[1].position_um = [5.0, 0.0, 0.0];
    cells[2].position_um = [-5.0, 0.0, 0.0];
    cells[3].position_um = [1.0, 0.0, 0.0];
    cells[1].population = PopulationId::from_index(1);
    let definition = |name: &str, parent| AgentType {
        id: name.into(),
        parent,
        kind: AgentKind::Cell,
        is_abstract: false,
        state: Vec::new(),
        rules: Vec::new(),
        field_hazards: Vec::new(),
        division_transition: None,
        interaction: None,
    };
    let mut program = Program::new(
        RuleProgram {
            types: vec![definition("base", None), definition("child", Some(0))],
            ..RuleProgram::default()
        },
        vec![0, 1],
        vec![None, None],
        vec![1.0, 1.0],
        2,
        1.0,
        &cells,
    )
    .unwrap();
    // A contained cell is closer but cannot be observed from the environment.
    program.live.get_mut(&3).unwrap().parent = Some(2);
    let cache = OnceCell::new();
    let scan = Snapshot {
        cells: &cells,
        program: &program,
        fields: &[],
        step: 0,
        cell: &cells[0],
        nearest_index: None,
    };
    let indexed = Snapshot {
        nearest_index: Some((0, &cache)),
        ..scan
    };

    assert_eq!(indexed.nearest(&[0], 5.0), Some(1));
    assert!(cache.get().is_some());
    for radius in [-1.0, 0.0, 4.99, 5.0, 7.0, 195.0] {
        for types in [&[0][..], &[1][..], &[0, 1][..]] {
            assert_eq!(indexed.nearest(types, radius), scan.nearest(types, radius));
        }
    }
    let contained = Snapshot {
        cell: &cells[3],
        nearest_index: Some((3, &cache)),
        ..indexed
    };
    assert_eq!(contained.nearest(&[0], 5.0), None);
}
