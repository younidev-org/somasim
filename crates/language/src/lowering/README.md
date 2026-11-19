# Model lowering

`../lowering.rs` owns document-wide ordering and name resolution. Start there when changing how declarations relate to each other. A block can reference an item declared later, while the resulting vectors still follow authored order for simulation and export.

`section.rs` is the shared block reader. Use it when adding a property so its accepted form, duplicate handling, and source location match the rest of the language. `cells.rs` handles population seeds and fixed cell behaviors. `environment.rs` handles domain geometry, field definitions, and supplies under named conditions.

Add a mechanism only once its typed representation is available in the shared model. Lower source-specific names and literal units in this folder. Send solver constraints and model-wide numerical checks through the existing validator so the CLI and Studio share the same numerical rules.
