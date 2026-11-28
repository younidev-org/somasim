# Model lowering

`../lowering.rs` owns document-wide ordering and name resolution. Start there when changing how declarations relate to each other. A block can reference an item declared later, while the resulting vectors still follow authored order for simulation and export.

`section.rs` is the shared block reader. It handles property shape, duplicate detection, source locations, and compile-time values. `cells.rs` handles population seeds and fixed cell behaviors. `environment.rs` handles domain geometry and shared field definitions. `condition.rs` flattens inherited supplies and founder overrides into ordinary condition settings so the runtime uses the same input contract for every condition.

`expression.rs` checks quantity dimensions and compiles expressions. It resolves parameters before configuration and state defaults. `rules.rs` flattens inheritance in the authored type table, whose slots match the native type table. Inherited state and rule indices stay stable. Rule-local observations can refer to earlier bindings. `measurements.rs` resolves completed-state counts and means and reuses the expression compiler for filters.

Add a mechanism only once its typed representation is available in the shared model. Lower source-specific names and literal units in this folder. Send solver constraints and model-wide numerical checks through the existing validator so the CLI and Studio share the same numerical rules.
