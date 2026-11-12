//! Generates a standalone BioDynaMo CPU project from a validated SomaSim model.

use anyhow::{Context, Result};
use somasim_validator::ValidatedModel;
use std::{fmt::Write, fs, path::Path};

/// Adapter revision and rootless container image used by the runtime.
pub const ENGINE_VERSION: &str = "v1.04";
pub const ENGINE_IMAGE: &str = "localhost/somasim-biodynamo:v1.04";

// Include templates so an installed CLI can generate projects without the source tree.
const TEMPLATES: &[(&str, &str)] = &[
    (
        "CMakeLists.txt",
        include_str!("../../../backends/biodynamo/templates/CMakeLists.txt"),
    ),
    (
        "selection.xml",
        include_str!("../../../backends/biodynamo/templates/selection.xml"),
    ),
    (
        "src/simulation.h",
        include_str!("../../../backends/biodynamo/templates/simulation.h"),
    ),
    (
        "src/main.cc",
        include_str!("../../../backends/biodynamo/templates/main.cc"),
    ),
];

/// Write the selected condition into a new project directory.
pub fn generate(model: &ValidatedModel, condition_id: &str, destination: &Path) -> Result<()> {
    let experiment = &model.experiment;
    let condition = experiment
        .conditions
        .iter()
        .find(|condition| condition.id == condition_id)
        .with_context(|| format!("unknown experiment condition {condition_id}"))?;
    let [min, max] = model.environment.bounds_um;
    let field = &model.environment.field;
    let types = &model.cells.types;
    let populations = &model.cells.populations;
    let type_index = |id: &str| types.iter().position(|cell| cell.id == id).unwrap();
    let interaction_radius = types
        .iter()
        .filter_map(|cell| cell.interaction.as_ref())
        .map(|rule| rule.radius_um)
        .fold(0.0, f64::max);
    let max_diameter = types
        .iter()
        .map(|cell| {
            if cell.growth_um3_per_min > 0.0 {
                cell.divide_at_um.unwrap_or(f64::from(max - min))
            } else {
                cell.diameter_um
            }
        })
        .fold(0.0, f64::max);
    let neighbor_box = interaction_radius.max(max_diameter).ceil() as u32;
    let max_volume = std::f64::consts::PI / 6.0 * f64::from(max - min).powi(3);
    let mut header = format!(
        "// Generated model constants for BioDynaMo {ENGINE_VERSION}.\n\
         #pragma once\nnamespace soma {{\n\
         constexpr double kMin = {min}, kMax = {max};\n\
         constexpr double kTimeStep = {:?};\n\
         constexpr double kDiffusion = {:?}, kDecay = {:?};\n\
         constexpr double kInitial = {:?}, kBoundary = {:?};\n\
         constexpr double kInteractionRadius = {interaction_radius:?};\n\
         constexpr int kNeighborBox = {neighbor_box}, kResolution = {};\n\
         constexpr unsigned kSeed = {}, kSteps = {}, kSnapshotInterval = {};\n\
         constexpr char kFieldName[] = {:?};\n\
         struct Type {{ double diameter, movement, growth, volume_limit, division_volume, consume, arrest_below, die_below;\n\
                        int target; double radius, kill_probability; }};\n\
         constexpr Type kTypes[] = {{\n",
        experiment.time_step_min,
        field.diffusion_um2_per_min,
        field.decay_per_min,
        condition.initial_oxygen_um,
        condition.boundary_oxygen_um,
        field.resolution,
        experiment.seed,
        experiment.steps,
        experiment.snapshot_interval,
        field.name,
    );
    for cell in types {
        let (consume, arrest, death) = cell.oxygen.as_ref().map_or((0.0, -1.0, -1.0), |rule| {
            (
                rule.consume_um_per_min * experiment.time_step_min,
                rule.arrest_below_um,
                rule.die_below_um.unwrap_or(-1.0),
            )
        });
        let (target, radius, probability) =
            cell.interaction.as_ref().map_or((-1, 0.0, 0.0), |rule| {
                (
                    type_index(&rule.target_type) as i32,
                    rule.radius_um,
                    rule.kill_probability,
                )
            });
        // Cap growth at the division diameter before BioDynaMo splits the cell.
        let division_volume = cell
            .divide_at_um
            .map(|diameter| std::f64::consts::PI / 6.0 * diameter.powi(3));
        let volume_limit = division_volume.unwrap_or(max_volume);
        writeln!(
            header,
            "  {{{:?}, {:?}, {:?}, {volume_limit:?}, {:?}, {consume:?}, {arrest:?}, {death:?}, {target}, {radius:?}, {probability:?}}},",
            cell.diameter_um,
            cell.movement_um,
            (cell.growth_um3_per_min * experiment.time_step_min).min(volume_limit),
            division_volume.unwrap_or(0.0),
        )?;
    }
    writeln!(
        header,
        "}};\nstruct Population {{ int type; unsigned count; bdm::Real3 center; double radius; }};\nconst Population kPopulations[] = {{"
    )?;
    for population in populations {
        let [x, y, z] = population.center_um;
        writeln!(
            header,
            "  {{{}, {}, {{{x:?}, {y:?}, {z:?}}}, {:?}}},",
            type_index(&population.cell_type),
            population.count,
            population.radius_um
        )?;
    }
    writeln!(
        header,
        "}};\nconstexpr int kPopulationCount = {};\n}}  // namespace soma",
        populations.len()
    )?;

    fs::create_dir(destination).with_context(|| format!("creating {}", destination.display()))?;
    fs::create_dir(destination.join("src"))?;
    for (path, content) in TEMPLATES {
        fs::write(destination.join(path), content)?;
    }
    fs::write(destination.join("src/model.h"), header)?;
    fs::write(
        destination.join("bdm.toml"),
        format!(
            "# Native BioDynaMo VTK output. The adapter selects the recorded steps.\n\
         [visualization]\nexport = true\ninterval = 1\nexport_generate_pvsm = false\n\
         [[visualize_agent]]\nname = \"SomaCell\"\nadditional_data_members = [\"population_\", \"arrested_\"]\n\
         [[visualize_diffusion]]\nname = {:?}\n",
            field.name
        ),
    )?;
    Ok(())
}
