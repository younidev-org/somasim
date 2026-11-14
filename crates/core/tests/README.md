# Core tests

Put a test at the boundary where its assertion makes sense. [world_transition.rs](world_transition.rs) exercises public world construction and observation. Use it for guarantees a runtime caller relies on, such as when a new ID becomes visible or which state a rejected step preserves.

Use [unit tests](unit/README.md) for an equation or private invariant that would be difficult to isolate through a whole world. Run both layers with `cargo nextest run --locked -p somasim-core`.
