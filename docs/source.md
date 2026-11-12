# Source files and run format

| Source | Responsibility |
| --- | --- |
| [`crates/model/src/lib.rs`](../crates/model/src/lib.rs) | Read the three YAML documents into the typed V1 model and keep their original text. |
| [`crates/validator/src/lib.rs`](../crates/validator/src/lib.rs) | Enforce schema versions, units, bounds, references, diffusion stability, and adapter capabilities. Expose an immutable validated model. |
| [`crates/compiler/src/lib.rs`](../crates/compiler/src/lib.rs) | Turn one validated condition into the constants, configuration, and build files for BioDynaMo v1.04. |
| [`backends/biodynamo/templates/simulation.h`](../backends/biodynamo/templates/simulation.h) | Define the agent identity, oxygen response, and cell behaviors. |
| [`backends/biodynamo/templates/main.cc`](../backends/biodynamo/templates/main.cc) | Seed agents and the field, configure the CPU scheduler, and export native VTK at the requested steps. |
| [`backends/biodynamo/templates/read_vtk.py`](../backends/biodynamo/templates/read_vtk.py) | Read the engine's parallel VTK exports with ParaView's VTK readers. |
| [`crates/runtime/src/lib.rs`](../crates/runtime/src/lib.rs) | Create a run, supervise its stages, atomically record state, and expose results. |
| [`crates/core/src/lib.rs`](../crates/core/src/lib.rs) | Advance the Rust cell colony with seeded growth, division, and spherical contact. |
| [`crates/runtime/src/rust_backend.rs`](../crates/runtime/src/rust_backend.rs) | Resolve the supported YAML subset and write Rust runs and VTK agent time series. |
| [`crates/runtime/src/process.rs`](../crates/runtime/src/process.rs) | Capture command output and signal the supervised process group on cancellation. |
| [`crates/runtime/src/results.rs`](../crates/runtime/src/results.rs) | Validate decoded frame order and write the viewer index, JSON frames, and counts CSV. |
| [`crates/cli/src/main.rs`](../crates/cli/src/main.rs) | Parse CLI arguments and call the shared services. |
| [`apps/desktop/src-tauri/src/main.rs`](../apps/desktop/src-tauri/src/main.rs) | Bridge Studio IPC to the shared services and keep the supervisor alive while a run is active. |
| [`apps/desktop/src/main.tsx`](../apps/desktop/src/main.tsx) | Edit the YAML documents, choose a condition, poll status, and control playback. |
| [`CellViewer.tsx`](../apps/desktop/src/CellViewer.tsx) and [`Counts.tsx`](../apps/desktop/src/Counts.tsx) | Render instanced cells and summarize the selected snapshot's populations and concentrations. |

The compiler embeds the engine templates, and Studio embeds the reference YAML. Changes to these files are included when the Rust targets are rebuilt.

## Run directory

- `run.json` records the condition, engine version, seed, thread count, timing, status, error, and relative output paths.
- `inputs/` holds the exact three source files used for the run.
- `run.log` captures build and runtime diagnostics. Studio shows the last 64 KiB.
- `project/` holds generated C++, CMake files, the build output, and `engine-time.csv` with seconds and peak RSS in KiB for the simulation and native export.
- `project/native/somasim-engine/` holds BioDynaMo's native `.pvtu`, `.vtu`, `.pvti`, and `.vti` exports. Open the parallel summary file in ParaView with its pieces in the same directory.
- `results/index.json` lists each captured step, physical time, total cells, counts and arrests by population, and field range. `results/<step>.json` adds cell coordinates and diameters. `results/counts.csv` contains the tabular metrics.

A run advances from prepared to building, built, running, converting, and succeeded. A command failure records an error. Stop requests are picked up by the supervising process, which terminates its own child group and records cancellation. Failed and cancelled directories retain the inputs, logs, and any outputs already written.

See the [Rust R1 run format and numerical contract](v2/r1.md) for native execution and exports.
