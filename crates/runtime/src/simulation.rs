//! Resolves a validated biological model and samples the simulation for output.

use crate::{
    Record, authored, measurements,
    results::{self, Cell, Frame},
    vtk::{Series, write_cells, write_field, write_regions},
};
use anyhow::{Context, Result};
use somasim_core::{
    ChemotaxisRule, DivisionRule, FieldBoundary, FieldRule, InteractionRule, Population,
    PopulationId, ScalarField, SphericalMechanics, StepPhase, World,
};
use somasim_model::FieldBoundaryPolicy;
use somasim_validator::ValidatedModel;
use std::{
    collections::BTreeMap,
    fmt, fs,
    fs::OpenOptions,
    io::Write,
    path::Path,
    time::{Duration, Instant},
};

/// A cancellation request observed at a simulation boundary. The supervisor uses this
/// outcome to distinguish a cooperative stop from a concurrent execution failure.
#[derive(Debug)]
pub(crate) struct Cancelled;

// Use the same display message for the CLI and other runtime callers.
impl fmt::Display for Cancelled {
    /// Format the cooperative-stop outcome for a caller reporting an interrupted run.
    ///
    /// # Parameters
    /// - `self`: The observed interruption.
    /// - `formatter`: Destination for the user-facing message.
    ///
    /// # Returns
    /// Success when the formatter accepts the message.
    ///
    /// # Errors
    /// Returns the formatter's error if writing fails.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Keep a stable message while the supervisor matches the type.
        formatter.write_str("run cancelled")
    }
}

// Preserve the typed outcome through the simulator's existing error path.
impl std::error::Error for Cancelled {}

/// Persist the effective runtime inputs next to the original authored sources.
/// The separate versioned artifact keeps older run records and view data readable.
///
/// # Parameters
/// - `root`: Prepared run directory.
/// - `configuration`: Resolved metadata for the selected condition.
///
/// # Returns
/// Success after the complete JSON artifact is published.
///
/// # Errors
/// Returns an error if serialization or writing fails.
fn write_configuration(root: &Path, configuration: &serde_json::Value) -> Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(root)?;
    serde_json::to_writer_pretty(&mut file, configuration)?;
    writeln!(file)?;
    file.persist(root.join("resolved.json"))?;
    Ok(())
}

/// Construct the seeded world through the same resolution path for preview and execution.
///
/// # Parameters
/// - `model`: Validated source including population rules and field geometry.
/// - `condition_index`: Index of the selected condition in authored order.
/// - `seed`: Effective seed for initialization and all later draws.
/// - `settings`: Effective mechanics already checked by the caller.
///
/// # Returns
/// The initialized world and resolved population rules, before any step has executed.
///
/// # Errors
/// Reports field setup or engine construction failures.
pub(crate) fn initial_world(
    model: &ValidatedModel,
    condition_index: usize,
    seed: u32,
    settings: Option<&crate::RecordedSphericalMechanics>,
) -> Result<(World, Vec<Population>)> {
    // Resolve the selected condition once for population overrides and field supplies.
    let condition = &model.experiment.conditions[condition_index];
    let dt = model.experiment.time_step_min;
    let named_populations = model.cells.populations.len();
    let created = authored::creation_types(model);
    let mut slots: Vec<_> = model
        .cells
        .populations
        .iter()
        .map(|population| {
            let ty = model
                .cells
                .types
                .iter()
                .position(|ty| ty.id == population.cell_type)
                .expect("validated founder type");
            (ty, Some(population))
        })
        .collect();
    slots.extend(created.iter().copied().map(|ty| (ty, None)));
    let bounds = model.environment.bounds_um.map(f64::from);
    let center = [(bounds[0] + bounds[1]) * 0.5; 3];
    let populations = slots
        .iter()
        .map(|&(type_index, population)| {
            let cell = &model.cells.types[type_index];
            // Changing placement keeps the same founder slots and random draws.
            let (center_um, radius_um) = population.map_or((center, 0.0), |population| {
                condition.seed_geometry(population)
            });
            Population {
                count: population.map_or(0, |population| population.count),
                center_um,
                radius_um,
                diameter_um: cell.diameter_um,
                growth_um3_per_step: cell.growth_um3_per_min * dt,
                divide_at_um: cell.divide_at_um,
                // Normalize a supplied axis once, scaling first to avoid overflow.
                division: cell.division.as_ref().map(|rule| DivisionRule {
                    // The event ratio is independent of time step and geometry.
                    daughter_to_parent_ratio: rule.daughter_to_parent_ratio,
                    // A missing axis retains the seeded direction at birth.
                    axis: rule.axis.map(|axis| {
                        // Validation guarantees a finite nonzero maximum component.
                        let scale = axis.iter().copied().map(f64::abs).fold(0.0, f64::max);
                        // At least one scaled component has absolute magnitude one.
                        let scaled = axis.map(|v| v / scale);
                        // Store one unit vector shared by all cells of this population.
                        let norm = scaled.iter().map(|v| v * v).sum::<f64>().sqrt();
                        // Preserve the authored direction in physical coordinates.
                        scaled.map(|v| v / norm)
                    }),
                }),
                // Resolve the named gradient field to its declaration slot.
                chemotaxis: cell.chemotaxis.as_ref().map(|rule| ChemotaxisRule {
                    // Source validation ensures this field exists.
                    field_index: model
                        .fields()
                        .iter()
                        .position(|field| field.name == rule.field)
                        .expect("validated chemotaxis field"),
                    // The authored distance is already expressed per step.
                    movement_um: rule.movement_um,
                }),
                movement_um: cell.movement_um,
                interaction: cell.interaction.as_ref().map(|rule| InteractionRule {
                    radius_um: rule.radius_um,
                    // Apply the validated condition override to the same local rule.
                    kill_probability: condition
                        .kill_probability_overrides
                        .get(&cell.id)
                        .copied()
                        .unwrap_or(rule.kill_probability),
                    target_populations: slots
                        .iter()
                        .enumerate()
                        .filter_map(|(index, (ty, _))| {
                            (model.cells.types[*ty].id == rule.target_type)
                                .then_some(PopulationId::from_index(index))
                        })
                        .collect(),
                }),
                field_rules: model
                    .field_rules(type_index)
                    .iter()
                    .map(|rule| FieldRule {
                        field_index: rule.field_index,
                        consume_um_per_step: rule.consume_per_step,
                        secrete_um_per_step: rule.secrete_per_step,
                        arrest_below_um: rule.arrest_below,
                        die_below_um: rule.die_below,
                    })
                    .collect(),
            }
        })
        .collect::<Vec<_>>();
    let legacy = model.environment.field.is_some();
    let declarations = model.fields();
    let supplies = model.field_supplies(condition_index);
    let fields = declarations
        .iter()
        .zip(supplies)
        .enumerate()
        .map(|(index, (field, supply))| {
            let resolution = field.resolution as usize;
            let spacing = (bounds[1] - bounds[0]) / (resolution - 1) as f64;
            let active = !legacy
                || supply.concentrations[0] != supply.concentrations[1]
                || field.diffusion_um2_per_min > 0.0
                || field.decay_per_min > 0.0
                || populations.iter().any(|p| {
                    p.field_rules.iter().any(|rule| rule.field_index == index)
                        || p.chemotaxis.is_some_and(|rule| rule.field_index == index)
                });
            active
                .then(|| {
                    // Resolve the declaration policy with the selected condition's supply.
                    let [initial, fixed_face] = supply.concentrations;
                    let boundary = match field.boundary_policy {
                        FieldBoundaryPolicy::FixedConcentration => {
                            FieldBoundary::FixedConcentration(fixed_face)
                        }
                        FieldBoundaryPolicy::ZeroFlux => FieldBoundary::ZeroFlux,
                    };
                    let mut grid = ScalarField::with_boundary(
                        bounds,
                        resolution,
                        initial,
                        boundary,
                        field.diffusion_um2_per_min * dt / spacing.powi(2),
                        field.decay_per_min * dt,
                    )?;
                    for entry in &supply.regions {
                        let region = &model.environment.regions[entry.region_index];
                        grid.configure_region(
                            |position| region.contains_point(position),
                            entry.initial_um,
                            entry.source_um_per_step,
                        );
                    }
                    Ok(grid)
                })
                .transpose()
        })
        .collect::<Result<Vec<_>>>()?;
    // The supervisor checks effective force settings against the validated source.
    let mechanics = settings.map(|settings| SphericalMechanics {
        // Use the same interval as biological rates and field transport.
        time_step_min: dt,
        // Resolve the displacement gate and cap before entering the scheduler.
        adherence: settings.adherence,
        max_displacement_um: settings.max_displacement_um,
        // Use the recorded validated force law for lookup and integration.
        interaction_margin_um: settings.coefficients.interaction_margin_um,
        repulsion: settings.coefficients.repulsion,
        attraction: settings.coefficients.attraction,
    });
    // Reject inconsistent engine inputs before seeding founders or opening result files.
    let world = World::from_resolved(bounds, seed, dt, &populations, fields, mechanics)?;
    let world = if model.experiment.snapshot_contacts {
        // Keep the same solver on the inline path and when workers are available.
        world.with_snapshot_contacts()
    } else {
        world
    };
    let world = if model.rules.types.is_empty() {
        world
    } else {
        let mut creation_slots = vec![None; model.rules.types.len()];
        for (index, ty) in created.into_iter().enumerate() {
            creation_slots[ty] = Some(named_populations + index);
        }
        world.with_authored(
            model.rules.clone(),
            slots.into_iter().map(|(ty, _)| ty).collect(),
            creation_slots,
            model.cells.types.iter().map(|ty| ty.diameter_um).collect(),
            named_populations,
            dt,
        )?
    };
    Ok((world, populations))
}

/// Copy renderable cells in world order so the preview and saved frame use the same units.
///
/// # Parameters
/// - `world`: Engine state at a completed step or immediately after seeding.
///
/// # Returns
/// Cells with stable IDs and their physical positions and diameters.
pub(crate) fn sample_cells(world: &World) -> Vec<Cell> {
    world
        .cells()
        .iter()
        .filter(|cell| world.agent_container(cell.id).is_none())
        .map(|cell| Cell {
            id: Some(cell.id),
            position_um: cell.position_um,
            diameter_um: cell.diameter_um(),
            population: cell.population.index(),
            arrested: cell.arrested,
        })
        .collect()
}

/// Execute the validated model for the condition recorded by the supervisor. Build the engine
/// from resolved rules and sample step zero, interval steps, and the final step so JSON, CSV,
/// and VTK exports refer to the same world states. The caller supplies the cancellation check
/// and records the terminal outcome.
///
/// # Parameters
/// - `root`: Prepared run directory that will receive the resolved settings and exports.
/// - `record`: Active run's chosen condition, seed, and persisted execution settings.
/// - `model`: Validated declarations from the exact archived source.
/// - `execution`: Effective worker policy used to configure an optional private pool.
/// - `cancelled`: Cooperative cancellation check polled at a completed-step boundary.
///
/// # Returns
/// Success after producing the final sampled state, complete exports, and timing report.
///
/// # Errors
/// Returns cancellation, setup or transition diagnostics, and output errors.
pub(crate) fn run(
    root: &Path,
    record: &Record,
    model: &ValidatedModel,
    execution: crate::Execution,
    cancelled: impl Fn() -> bool,
) -> Result<()> {
    // Keep timing outside scientific artifacts and capture partial work on early exit.
    let started = Instant::now();
    let mut setup = None;
    let mut simulation = Duration::ZERO;
    let mut export = Duration::ZERO;
    let mut phases = BTreeMap::new();
    let mut field_times = vec![Duration::ZERO; model.fields().len()];
    let mut completed_steps = 0;
    let mut snapshots = 0;
    let result = (|| -> Result<()> {
        // Include private pool initialization in the setup time.
        let pool = execution.pool()?;
        let condition_index = model
            .experiment
            .conditions
            .iter()
            .position(|condition| condition.id == record.condition)
            .context("saved model does not contain the recorded condition")?;
        let dt = model.experiment.time_step_min;
        let bounds = model.environment.bounds_um.map(f64::from);
        let declarations = model.fields();
        let supplies = model.field_supplies(condition_index);
        let legacy = model.environment.field.is_some();
        // Reuse the same setup path that produces the in-memory Studio preview.
        let (mut world, populations) = initial_world(
            model,
            condition_index,
            record.seed,
            record.spherical_mechanics.as_ref(),
        )?;
        // Record the same ordered definitions used to construct the world.
        let resolved_populations: Vec<_> = populations.iter().zip(&model.cells.populations)
            .map(|(population, declaration)| serde_json::json!({
                "name": declaration.id,
                "cell_type": declaration.cell_type,
                "seed_region": declaration.region,
                "count": population.count,
                "center_um": population.center_um,
                "radius_um": population.radius_um,
                "diameter_um": population.diameter_um,
                "movement_um_per_step": population.movement_um,
                "growth_um3_per_step": population.growth_um3_per_step,
                "divide_at_um": population.divide_at_um,
                "division": population.division.map(|rule| serde_json::json!({
                    "daughter_to_parent_ratio": rule.daughter_to_parent_ratio, "axis": rule.axis,
                })),
                "chemotaxis": population.chemotaxis.map(|rule| serde_json::json!({
                    "field_index": rule.field_index, "movement_um_per_step": rule.movement_um,
                })),
                "interaction": population.interaction.as_ref().map(|rule| serde_json::json!({
                    "target_population_indices": rule.target_populations.iter().map(|id| id.index()).collect::<Vec<_>>(),
                    "radius_um": rule.radius_um, "kill_probability_per_step": rule.kill_probability,
                })),
                "field_rules": population.field_rules.iter().map(|rule| serde_json::json!({
                    "field_index": rule.field_index,
                    "consume_um_per_step": rule.consume_um_per_step,
                    "secrete_um_per_step": rule.secrete_um_per_step,
                    "arrest_below_um": rule.arrest_below_um,
                    "die_below_um": rule.die_below_um,
                })).collect::<Vec<_>>(),
            })).collect();
        // Record transport coefficients in the units and discretization the solver uses.
        let resolved_fields: Vec<_> = declarations.iter().zip(supplies).zip(world.fields())
            .map(|((field, supply), grid)| {
                let spacing = (bounds[1] - bounds[0]) / f64::from(field.resolution - 1);
                serde_json::json!({
                    "name": field.name, "active": grid.is_some(), "resolution": field.resolution,
                    "spacing_um": spacing,
                    "diffusion_step": field.diffusion_um2_per_min * dt / spacing.powi(2),
                    "decay_step": field.decay_per_min * dt,
                    "initial_um": supply.concentrations[0],
                    "boundary": match field.boundary_policy {
                        FieldBoundaryPolicy::FixedConcentration => serde_json::json!({
                            "policy": "fixed_concentration", "concentration_um": supply.concentrations[1],
                        }),
                        FieldBoundaryPolicy::ZeroFlux => serde_json::json!({"policy": "zero_flux"}),
                    },
                    "regional_supply": supply.regions.iter().map(|entry| serde_json::json!({
                        "region_index": entry.region_index, "initial_um": entry.initial_um,
                        "source_um_per_step": entry.source_um_per_step,
                    })).collect::<Vec<_>>(),
                })
            }).collect();
        write_configuration(
            root,
            &serde_json::json!({
                "schema_version": 1,
                "output_schema_version": results::SCHEMA_VERSION,
                "language_version": record.language_version,
                "engine_version": somasim_core::VERSION,
                "execution_mode": execution.mode,
                "requested_threads": execution.requested_threads,
                "automatic_threads": execution.automatic,
                "effective_threads": execution.effective_threads,
                "threads": record.threads,
                "condition": record.condition,
                "seed": record.seed,
                "steps": record.steps,
                "time_step_min": dt,
                "snapshot_interval": record.snapshot_interval,
                "units": {"length": results::LENGTH_UNIT, "time": "min", "volume": "µm³", "concentration": "µM"},
                "bounds_um": bounds,
                "mechanics": record.spherical_mechanics.as_ref().map_or_else(
                    || serde_json::json!({"solver": if record.snapshot_contacts {
                        somasim_core::SNAPSHOT_CONTACT_VERSION
                    } else {
                        "positional_relaxation"
                    }}),
                    |settings| serde_json::json!(settings),
                ),
                "regions": model.environment.regions,
                "populations": resolved_populations,
                "fields": resolved_fields,
            }),
        )?;
        // Identify the failed export stage even when a system I/O error omits the path.
        let observations = measurements::plan(model, &world);
        let mut output = results::Writer::new(
            root,
            record,
            if legacy { &[] } else { declarations },
            measurements::definitions(model),
        )
        .context("creating scientific results")?;
        let directory = root.join("vtk");
        // Reserve the directory before any VTK file is published.
        fs::create_dir(&directory).context("creating VTK output directory")?;
        // Publish the same static regions recorded with the resolved settings.
        write_regions(&directory.join("regions.json"), &model.environment.regions)?;
        let mut series = Series::create(&directory.join("cells.pvd"))?;
        let mut field_series = declarations
            .iter()
            .zip(world.fields())
            .map(|(field, grid)| {
                let stem = if legacy {
                    "oxygen".into()
                } else {
                    format!("field-{}", field.name)
                };
                let series = grid
                    .as_ref()
                    .map(|_| Series::create(&directory.join(format!("{stem}.pvd"))))
                    .transpose()?;
                Ok((stem, series))
            })
            .collect::<Result<Vec<_>>>()?;
        let mut log = OpenOptions::new().append(true).open(root.join("run.log"))?;
        writeln!(
            log,
            "Running {} with {} CPU worker(s) (requested {})",
            somasim_core::VERSION,
            execution.effective_threads,
            execution.requested_threads
        )?;
        setup = Some(started.elapsed());
        let steps = model.experiment.steps;
        for scheduled_step in 0..=steps {
            // Only an observed request interrupts execution. A concurrent error remains a failure.
            if cancelled() {
                return Err(Cancelled.into());
            }
            // Step zero exports the initialized world. Later frames use completed transitions.
            if scheduled_step > 0 {
                let step_started = Instant::now();
                let result = world.step_with_pool(pool.as_ref(), |phase, elapsed| {
                    // Use declaration slots for field names, keeping disabled fields out of the totals.
                    let system = match phase {
                        StepPhase::Validation => "validation",
                        StepPhase::LocalInteractions => "local_interactions",
                        StepPhase::FieldSensing => "field_sensing",
                        StepPhase::CapacityCheck => "capacity_check",
                        StepPhase::ExchangeAndRemoval => "exchange_and_removal",
                        StepPhase::MovementGrowthDivision => "movement_growth_division",
                        StepPhase::Mechanics => "mechanics",
                        StepPhase::FieldAdvance(slot) => {
                            field_times[slot] += elapsed;
                            return;
                        }
                    };
                    *phases.entry(system).or_insert(Duration::ZERO) += elapsed;
                });
                simulation += step_started.elapsed();
                result
                    .with_context(|| format!("advancing Rust engine at step {scheduled_step}"))?;
                completed_steps = world.step_index();
            }
            let step = world.step_index();
            // Always export the terminal state, even when it falls between sample intervals.
            if step % model.experiment.snapshot_interval != 0 && step != steps {
                continue;
            }
            let export_started = Instant::now();
            let exported = (|| -> Result<()> {
                let ranges = world.fields().iter().zip(supplies).map(|(grid, supply)| {
                    grid.as_ref()
                        .map_or(supply.concentrations, ScalarField::range_um)
                });
                let frame = Frame {
                    step,
                    time_min: f64::from(step) * dt,
                    field_range_um: if legacy { ranges.clone().next() } else { None },
                    field_ranges_um: if legacy {
                        Default::default()
                    } else {
                        declarations
                            .iter()
                            .map(|field| field.name.clone())
                            .zip(ranges)
                            .collect()
                    },
                    cells: sample_cells(&world),
                    agents: authored::sample(&world, model),
                };
                output.frame(&frame, observations.sample(&world)?)?;
                let name = format!("cells-{step}.vtp");
                write_cells(&directory.join(&name), &frame)?;
                series.frame(frame.time_min, &name)?;
                for ((field, grid), (stem, series)) in declarations
                    .iter()
                    .zip(world.fields())
                    .zip(&mut field_series)
                {
                    if let (Some(grid), Some(series)) = (grid, series) {
                        let name = format!("{stem}-{step}.vti");
                        let scalar = if legacy {
                            "oxygen_um".into()
                        } else {
                            format!("{}_um", field.name)
                        };
                        // Use the frame's exact time for both the dataset and its collection entry.
                        write_field(&directory.join(&name), grid, &scalar, frame.time_min)?;
                        series.frame(frame.time_min, &name)?;
                    }
                }
                writeln!(log, "SomaSim step {step}/{steps}")?;
                Ok(())
            })();
            export += export_started.elapsed();
            exported?;
            snapshots += 1;
        }
        let export_started = Instant::now();
        let finalized = (|| -> Result<()> {
            series.finish()?;
            for (_, series) in field_series {
                if let Some(series) = series {
                    series.finish()?;
                }
            }
            output.finish()
        })();
        export += export_started.elapsed();
        finalized
    })();
    let fields: BTreeMap<_, _> = model
        .fields()
        .iter()
        .zip(field_times)
        .map(|(field, elapsed)| (field.name.as_str(), elapsed.as_secs_f64()))
        .collect();
    let phases: BTreeMap<_, _> = phases
        .into_iter()
        .map(|(phase, elapsed)| (phase, elapsed.as_secs_f64()))
        .collect();
    let transport: f64 = fields.values().sum();
    let report = serde_json::json!({
        "schema_version": 1,
        "engine_version": somasim_core::VERSION,
        "condition": record.condition,
        "threads": record.threads,
        "requested_threads": execution.requested_threads,
        "effective_threads": execution.effective_threads,
        "execution_mode": execution.mode,
        "automatic_threads": execution.automatic,
        "requested_steps": model.experiment.steps,
        "completed_steps": completed_steps,
        "exported_snapshots": snapshots,
        "simulated_time_min": f64::from(completed_steps) * model.experiment.time_step_min,
        "wall_seconds": {
            "total": started.elapsed().as_secs_f64(),
            "setup": setup.map(|elapsed| elapsed.as_secs_f64()),
            "simulation": simulation.as_secs_f64(),
            "snapshot_and_export": export.as_secs_f64()
        },
        "phase_seconds": phases,
        "field_transport_seconds": transport,
        "field_transport_seconds_by_name": fields
    });
    let saved = (|| -> Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(root)?;
        serde_json::to_writer_pretty(&mut file, &report)?;
        writeln!(file)?;
        file.persist(root.join("timing.json"))?;
        Ok(())
    })();
    // A reporting failure must never hide the original execution error.
    result.and(saved)
}
