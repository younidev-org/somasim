# Scheduler and lifecycle

Read [the parent scheduler](../scheduler.rs) to find the boundary between proposing effects and committing them. Read [lifecycle.rs](lifecycle.rs) to follow an accepted proposal into movement, growth, and birth.

The [authored scheduler](authored.rs) plans rule groups on top of the same numerical kernels. The [authored module guide](authored/README.md) explains the lifetime of its observations and tentative writes.

Place a change according to what it alters. An observation or precedence change belongs with planning. A change to parent or daughter placement belongs with lifecycle commit. If an operation can affect capacity, draw order, or a daughter’s first observation, review both files together and check the [transition contract](../../../../docs/development/world-transition.md).
