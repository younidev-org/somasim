# Engine source map

Follow a simulation from resolved inputs to a completed state. [The public API](lib.rs) exposes the types an adapter needs. [State](state/README.md) owns the run, [behavior](behavior/README.md) interprets observations, and [the scheduler](scheduler/README.md) decides when changes take effect. [Environment](environment/README.md) supplies the spatial and numerical operations used by those phases.

| When changing | Start here |
| --- | --- |
| A numerical input bound shared with model validation | [Limits](limits.rs) |
| A stable failure code or how it is rendered | [Diagnostics](diagnostic.rs) |
| A geometry or seeded sampling operation used by multiple mechanisms | [Shared math](math.rs) |

Place a rule with the mechanism that gives it meaning. Share math when callers rely on the same equation or draw convention. Read the [transition guide](../../../docs/development/world-transition.md) before changing visibility, numerical behavior, or replay.
