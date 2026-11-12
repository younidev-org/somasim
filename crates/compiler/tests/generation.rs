//! Checks the compiler contract before handing generated files to BioDynaMo.

use somasim_compiler::generate;
use somasim_model::{Model, Sources};
use somasim_validator::validate;
use std::{fs, path::Path};

#[test]
fn emits_the_selected_condition_without_overwriting_existing_projects() {
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/tumor-spheroid");
    let model = validate(Model::parse(&Sources::read(&example).unwrap()).unwrap()).unwrap();
    let root = tempfile::tempdir().unwrap();
    let normal = root.path().join("normal");
    let reduced = root.path().join("reduced");
    generate(&model, "normal", &normal).unwrap();
    generate(&model, "reduced", &reduced).unwrap();
    let read = |dir: &Path| fs::read_to_string(dir.join("src/model.h")).unwrap();
    assert!(read(&normal).contains("kInitial = 40.0"));
    assert!(read(&reduced).contains("kInitial = 8.0"));
    assert!(read(&normal).contains("{0, 1000,"));
    assert!(generate(&model, "reduced", &normal).is_err());
    assert!(read(&normal).contains("kInitial = 40.0"));
    assert!(generate(&model, "missing", &root.path().join("missing")).is_err());
    assert!(!root.path().join("missing").exists());
}
