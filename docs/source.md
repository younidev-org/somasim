# Source files and run format

| Source | Responsibility |
| --- | --- |
| [`crates/model/src/lib.rs`](../crates/model/src/lib.rs) | Parse the three YAML files into typed model inputs and retain their source text. |
| [`crates/validator/src/lib.rs`](../crates/validator/src/lib.rs) | Validate schema, units, references, biological capabilities, and diffusion stability. |
| [`crates/core/src/lib.rs`](../crates/core/src/lib.rs) | Advance the Rust colony through interactions, uptake, movement, growth, division, death, and contact. The core owns seeded randomness and stable IDs. |
| [`crates/core/src/spatial.rs`](../crates/core/src/spatial.rs) | Index cell centers for local interactions and mechanical contact. |
| [`crates/core/src/oxygen.rs`](../crates/core/src/oxygen.rs) | Sample and advance a node-centered oxygen field with fixed boundaries, diffusion, decay, and uptake. |
| [`crates/runtime/src/lib.rs`](../crates/runtime/src/lib.rs) | Validate executable input, reserve a run, supervise execution, handle cancellation, and read saved runs. |
| [`crates/runtime/src/simulation.rs`](../crates/runtime/src/simulation.rs) | Resolve validated populations into core rules, step the simulation, and sample full-resolution frames. |
| [`crates/runtime/src/results.rs`](../crates/runtime/src/results.rs) | Write viewer frames, the result index, and counts CSV. |
| [`crates/runtime/src/vtk.rs`](../crates/runtime/src/vtk.rs) | Serialize cell PolyData and oxygen ImageData with vtkio and index the files by simulation time. |
| [`crates/cli/src/main.rs`](../crates/cli/src/main.rs) | Expose validation, execution, cancellation, and inspection in the terminal. |
| [`apps/desktop/src-tauri/src/main.rs`](../apps/desktop/src-tauri/src/main.rs) | Embed the YAML examples and bridge Studio to the shared runtime. |
| [`apps/desktop/src/main.tsx`](../apps/desktop/src/main.tsx) | Edit YAML, choose conditions, inspect runs, and control playback. |
| [`CellViewer.tsx`](../apps/desktop/src/CellViewer.tsx) and [`Counts.tsx`](../apps/desktop/src/Counts.tsx) | Render cells and summarize the selected frame's population and oxygen measurements. |

The runtime uses vtkio for cell datasets and typed oxygen payloads. It writes ParaView collection indexes and streams oxygen data to retain double-precision grid geometry. [vtkio documentation](https://docs.rs/vtkio/latest/vtkio/)

The biological core depends on resolved numerical rules. Parsing, VTK serialization, disk I/O, and GUI state live outside the core.

## Run directory

- `run.json` records the engine version, condition, seed, thread count, time step, status, error, and relative output paths.
- `inputs/` holds the exact YAML files used for the run.
- `run.log` records progress. Studio shows the last 64 KiB.
- `results/index.json` records each captured step, physical time, total cells, population counts, arrest counts, and oxygen range. `results/<step>.json` adds stable cell IDs, positions, and diameters. `results/counts.csv` records the tabular measurements.
- `vtk/cells.pvd` indexes full-resolution `.vtp` frames in simulated minutes. Points and diameters use micrometers. Point data carries `cell_id`, `diameter_um`, the zero-based `population` index, and `arrested`.
- On active-oxygen runs, `vtk/oxygen.pvd` indexes `.vti` frames at the same times. `oxygen_um` stores micromolar concentrations on grid nodes. The uniform inert cell-division model uses agent-only VTK export.

The supervisor atomically records transitions from prepared to running and then succeeded, failed, or cancelled. It checks stop requests between steps. Failed or cancelled runs retain input, logs, and any partial output.

## Archived results

Completed older runs remain readable in Studio and through `somasim inspect`. Archived V1 frames can omit cell IDs and may point to the old VTK export layout. New runs use the Rust engine and `somasim run`; generation, build, start, and backend-selection commands were retired.
