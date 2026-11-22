//! Slot-resolved observations sampled from completed worlds in declaration order.

use crate::rules::Expr;

/// An authored query with a readable label for saved results.
#[derive(Debug)]
pub struct Measurement {
    pub label: String,
    pub kind: MeasurementKind,
}

/// Count live agents or average a scalar lattice within a region.
#[derive(Debug)]
pub enum MeasurementKind {
    Count {
        target: CountTarget,
        scope: CountScope,
        /// A predicate compiled against each candidate type's state layout.
        predicates: Vec<(usize, Expr)>,
    },
    Mean {
        field: usize,
        region: usize,
    },
}

/// A positional selector or the direct contents of matching containers.
#[derive(Clone, Copy, Debug)]
pub enum CountScope {
    Environment,
    Region(usize),
    Contents(usize),
}

/// Match a specific founder population or the selected type and its descendants.
#[derive(Clone, Copy, Debug)]
pub enum CountTarget {
    Population(usize),
    Type(usize),
}
