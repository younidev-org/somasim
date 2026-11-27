//! Sample authored observations at the same completed boundaries as the VTK writer.
//! Grid masks are fixed for a run and are resolved once from the export's x-fastest geometry.

use crate::results::MeasurementSeries;
use anyhow::{Context, Result};
use somasim_core::World;
use somasim_model::{CountScope, CountTarget, Measurement, MeasurementKind, Region};
use somasim_validator::ValidatedModel;
use std::ops::Range;

/// Resolve display metadata in the same order as the saved sample values.
///
/// # Parameters
/// - `model`: Validated measurements in original declaration order.
///
/// # Returns
/// Labels and display units aligned with the sample array written for every frame.
pub(crate) fn definitions(model: &ValidatedModel) -> Vec<MeasurementSeries> {
    model
        // Match the same declaration index used by the evaluator and the saved index.
        .measurements
        .iter()
        .map(|measurement| MeasurementSeries {
            // Retain the author-facing name for inspection and comparison.
            label: measurement.label.clone(),
            // Report the units of the persisted values.
            unit: match measurement.kind {
                MeasurementKind::Count { .. } => "cells",
                MeasurementKind::Mean { .. } => "µM",
            }
            .into(),
        })
        .collect()
}

/// Resolve reusable field masks and type indices for one run.
///
/// # Parameters
/// - `model`: Validated source declarations and ordered measurement list.
/// - `world`: Initialized world with the field geometry used for all samples.
///
/// # Returns
/// Observations that can be evaluated repeatedly without rebuilding grid masks.
pub(crate) fn plan<'a>(model: &'a ValidatedModel, world: &World) -> Sampler<'a> {
    // Grid geometry and regions remain fixed for all snapshots from this run.
    let masks = model
        .measurements
        .iter()
        .map(|measurement| match measurement.kind {
            MeasurementKind::Mean { field, region } => world.fields()[field]
                .as_ref()
                .map(|grid| nodes_in(grid, &model.environment.regions[region])),
            MeasurementKind::Count { .. } => None,
        })
        .collect();
    // Fixed-rule worlds have no authored type table to look up at sample time.
    let population_types = model
        .cells
        .populations
        .iter()
        .map(|population| {
            model
                .cells
                .types
                .iter()
                .position(|ty| ty.id == population.cell_type)
                .expect("validated population type")
        })
        .collect();
    // Borrow the model so masks and selectors always use the same declaration slots.
    Sampler {
        model,
        masks,
        population_types,
    }
}

/// Prepared read-only queries for one world.
pub(crate) struct Sampler<'a> {
    /// Ordered measurement definitions and type hierarchy for this run.
    model: &'a ValidatedModel,
    /// Optional x-fastest grid mask per measurement. Counts require no mask.
    masks: Vec<Option<Vec<Range<usize>>>>,
    /// Native type slot for each declared population in a fixed-rule world.
    population_types: Vec<usize>,
}

impl Sampler<'_> {
    /// Evaluate the configured queries against one completed world.
    ///
    /// # Parameters
    /// - `self`: Plan built from this world's geometry and resolved declarations.
    /// - `world`: A completed state using the geometry supplied to the sampler.
    ///
    /// # Returns
    /// One value per declaration, with absent means represented as null.
    ///
    /// # Errors
    /// Reports a numerical evaluation failure with its measurement label.
    pub(crate) fn sample(&self, world: &World) -> Result<Vec<Option<f64>>> {
        self.model
            .measurements
            .iter()
            .zip(&self.masks)
            .map(|(measurement, mask)| {
                self.value(measurement, mask.as_deref(), world)
                    .with_context(|| format!("sampling {}", measurement.label))
            })
            .collect()
    }

    /// Evaluate one selector or grid mean. Keep an absent spatial sample separate
    /// from a valid zero count or concentration.
    ///
    /// # Parameters
    /// - `self`: Measurement plan with fixed field masks and type bindings.
    /// - `measurement`: Checked selector or field query in declaration order.
    /// - `mask`: Selected x-fastest rows, when this is a grid mean.
    /// - `world`: Completed cells, authored state, and scalar concentrations.
    ///
    /// # Returns
    /// Count in cells, mean in µM, or absence for an empty mask.
    ///
    /// # Errors
    /// Propagates a rejected authored predicate.
    ///
    /// # Panics
    /// Panics if the world no longer has the grid or population slots used by the plan.
    fn value(
        &self,
        measurement: &Measurement,
        mask: Option<&[Range<usize>]>,
        world: &World,
    ) -> Result<Option<f64>> {
        match &measurement.kind {
            MeasurementKind::Count {
                target,
                scope,
                predicates,
            } => {
                // Start from zero so a valid empty population remains a numeric sample.
                let mut count = 0;
                for cell in world.cells() {
                    // Authored transitions can change type. Native cells use their population binding.
                    let ty = world
                        .agent_type(cell.id)
                        .unwrap_or_else(|| self.population_types[cell.population.index()]);
                    // Resolve exact population identity independently of subtype matching.
                    let matched = match target {
                        CountTarget::Population(population) => {
                            cell.population.index() == *population
                        }
                        CountTarget::Type(target) => self.matches_type(ty, *target),
                    };
                    // Reject out-of-scope cells before evaluating a potentially fallible predicate.
                    if !matched || !self.inside(world, cell, *scope) {
                        continue;
                    }
                    // A type-specific predicate uses the actor's own state layout.
                    if let Some((_, predicate)) = predicates.iter().find(|(slot, _)| *slot == ty)
                        && !world.measurement_predicate(cell.id, predicate)?
                    {
                        continue;
                    }
                    // Count each eligible live identity once.
                    count += 1;
                }
                Ok(Some(f64::from(count)))
            }
            MeasurementKind::Mean { field, .. } => {
                // An empty or unavailable grid sample has no mean.
                let Some(nodes) = mask.filter(|nodes| !nodes.is_empty()) else {
                    return Ok(None);
                };
                let grid = world.fields()[*field].as_ref().expect("bound grid");
                // Borrow the flat concentration buffer once for all rows in the mask.
                let values = grid.values();
                // The solver and VTK represent all sampled nodes with equal weights.
                let weight = 1.0 / nodes.iter().map(Range::len).sum::<usize>() as f64;
                Ok(Some(
                    nodes
                        .iter()
                        // Preserve x-fastest summation order so measurements replay exactly.
                        .flat_map(|row| &values[row.clone()])
                        .map(|value| value * weight)
                        .sum::<f64>(),
                ))
            }
        }
    }

    /// Select a cell by its completed compartment and geometric membership.
    /// Environment and region scopes observe free cells.
    ///
    /// # Parameters
    /// - `self`: Resolved plan containing named region and type declarations.
    /// - `world`: Completed world supplying containment edges.
    /// - `cell`: Live cell whose scope is being checked.
    /// - `scope`: Environment, named region, or direct container type.
    ///
    /// # Returns
    /// Whether the cell belongs to the requested measurement scope.
    fn inside(&self, world: &World, cell: &somasim_core::Cell, scope: CountScope) -> bool {
        // A contained cell can share its host's center while remaining outside the environment scope.
        let parent = world.agent_container(cell.id);
        match scope {
            CountScope::Environment => parent.is_none(),
            CountScope::Region(slot) => {
                parent.is_none()
                    && self.model.environment.regions[slot].contains_point(cell.position_um)
            }
            CountScope::Contents(ty) => parent
                .and_then(|id| world.agent_type(id))
                .is_some_and(|actual| self.matches_type(actual, ty)),
        }
    }

    /// Check a concrete type against a selector that also matches its descendants.
    ///
    /// # Parameters
    /// - `self`: Plan borrowing the validated acyclic inheritance table.
    /// - `ty`: Candidate's resolved type slot.
    /// - `target`: Requested type slot.
    ///
    /// # Returns
    /// Whether an ancestor or the candidate itself matches the target.
    fn matches_type(&self, mut ty: usize, target: usize) -> bool {
        // Walk direct parent links and stop at the root.
        loop {
            if ty == target {
                return true;
            }
            let Some(parent) = self.model.rules.types.get(ty).and_then(|ty| ty.parent) else {
                return false;
            };
            ty = parent;
        }
    }
}

/// Build a row-span mask. Each convex region intersects an x-fastest row at
/// most once, so a full-domain mask uses quadratic storage.
///
/// # Parameters
/// - `grid`: Grid supplying the origin, spacing in µm, and side length.
/// - `region`: Closed geometric region used to select node centers.
///
/// # Returns
/// Nonempty contiguous x intervals in z, y row order.
fn nodes_in(grid: &somasim_core::ScalarField, region: &Region) -> Vec<Range<usize>> {
    // Use the same physical node positions that the VTK writer publishes.
    let (origin, spacing, resolution) = grid.geometry();
    (0..resolution.pow(2))
        .filter_map(|row| {
            let matches = |x| {
                let axes = [x, row % resolution, row / resolution];
                region.contains_point(axes.map(|index| origin + spacing * index as f64))
            };
            // Convexity guarantees every sample between the endpoints is selected.
            let first = (0..resolution).find(|&x| matches(x))?;
            let last = (first..resolution).rfind(|&x| matches(x))?;
            // Convert the inclusive endpoint to a half-open flat slice.
            let begin = row * resolution;
            Some(begin + first..begin + last + 1)
        })
        .collect()
}
