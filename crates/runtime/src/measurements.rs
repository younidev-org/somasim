//! Sample authored observations at the same completed boundaries as the VTK writer.
//! Grid masks are fixed for a run and are resolved once from the export's x-fastest geometry.

use crate::results::MeasurementSeries;
use anyhow::{Context, Result};
use somasim_core::World;
use somasim_model::{CountScope, CountTarget, Measurement, MeasurementKind, Region};
use somasim_validator::ValidatedModel;
use std::ops::Range;

/// Resolve display metadata in the same order as the saved sample values.
pub(crate) fn definitions(model: &ValidatedModel) -> Vec<MeasurementSeries> {
    model
        .measurements
        .iter()
        .map(|measurement| MeasurementSeries {
            label: measurement.label.clone(),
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
    Sampler {
        model,
        masks,
        population_types,
    }
}

/// Prepared read-only queries for one world.
pub(crate) struct Sampler<'a> {
    model: &'a ValidatedModel,
    masks: Vec<Option<Vec<Range<usize>>>>,
    population_types: Vec<usize>,
}

impl Sampler<'_> {
    /// Evaluate the configured queries against one completed world.
    ///
    /// # Parameters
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
                let mut count = 0;
                for cell in world.cells() {
                    let ty = world
                        .agent_type(cell.id)
                        .unwrap_or_else(|| self.population_types[cell.population.index()]);
                    let matched = match target {
                        CountTarget::Population(population) => {
                            cell.population.index() == *population
                        }
                        CountTarget::Type(target) => self.matches_type(ty, *target),
                    };
                    if !matched || !self.inside(world, cell, *scope) {
                        continue;
                    }
                    if let Some((_, predicate)) = predicates.iter().find(|(slot, _)| *slot == ty) {
                        if !world.measurement_predicate(cell.id, predicate)? {
                            continue;
                        }
                    }
                    count += 1;
                }
                Ok(Some(f64::from(count)))
            }
            MeasurementKind::Mean { field, .. } => {
                let Some(nodes) = mask.filter(|nodes| !nodes.is_empty()) else {
                    return Ok(None);
                };
                let grid = world.fields()[*field].as_ref().expect("bound grid");
                // The solver and VTK represent all sampled nodes with equal weights.
                let weight = 1.0 / nodes.iter().map(Range::len).sum::<usize>() as f64;
                Ok(Some(
                    nodes
                        .iter()
                        .flat_map(|row| &grid.values()[row.clone()])
                        .map(|value| value * weight)
                        .sum::<f64>(),
                ))
            }
        }
    }

    fn inside(&self, world: &World, cell: &somasim_core::Cell, scope: CountScope) -> bool {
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

    fn matches_type(&self, mut ty: usize, target: usize) -> bool {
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
fn nodes_in(grid: &somasim_core::ScalarField, region: &Region) -> Vec<Range<usize>> {
    let (origin, spacing, resolution) = grid.geometry();
    (0..resolution.pow(2))
        .filter_map(|row| {
            let matches = |x| {
                let axes = [x, row % resolution, row / resolution];
                region.contains_point(axes.map(|index| origin + spacing * index as f64))
            };
            let first = (0..resolution).find(|&x| matches(x))?;
            let last = (first..resolution).rfind(|&x| matches(x))?;
            let begin = row * resolution;
            Some(begin + first..begin + last + 1)
        })
        .collect()
}
