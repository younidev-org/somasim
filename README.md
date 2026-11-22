<p align="center">
  <img src=".github/workflows/assets/soma-simulator-studio-banner.png"
       alt="SomaSim Studio Banner"
       width="100%">
</p>
SomaSim Studio is an agent-based biological simulator for cells and populations. Its Rust engine models growth, division, movement, cell interactions, and oxygen-dependent arrest and survival. The CLI and Studio run the same `.soma` models and `.somaproj` projects and produce viewer snapshots, CSV counts, and VTK datasets.

The planned Studio workflow combines a Monaco editor for one `.soma` model per project, user-authored tissue microenvironments, the Rust biological engine, vtk.js playback, and VTK export. See the [MVP checklist](docs/MVP_CHECKLIST.md).

## Run a simulation

Install Rust and run these commands from the repository root.

```sh
cargo build --locked --release -p somasim-cli
mkdir -p runs
target/release/somasim run examples/projects/cell-division/cell-division.somaproj runs/division
target/release/somasim run examples/projects/oxygen-limited-growth/oxygen-limited-growth.somaproj runs/oxygen-normal --condition normal
target/release/somasim run examples/projects/oxygen-limited-growth/oxygen-limited-growth.somaproj runs/oxygen-reduced --condition reduced
```

Each run needs a fresh output directory. If you omit the condition, SomaSim uses the first `CONDITION` in the model. Run `somasim validate MODEL.soma` to check a model, `somasim inspect RUN_DIR --logs` for its status and log, or `somasim stop RUN_DIR` from another terminal to cancel. The Git-ignored `runs/` directory can contain logs with local paths.

The CLI and Studio accept `.soma` and `.somaproj` as model inputs. You can reopen completed historical runs from their original run directories. To rerun an old YAML model, author its settings in Soma or use its ported example.

## Launch Studio

Install Node.js, pnpm, and the [Tauri platform prerequisites](https://v2.tauri.app/start/prerequisites/).

```sh
pnpm --dir apps/desktop install --frozen-lockfile
pnpm --dir apps/desktop tauri dev
```

Switch to **Simulation** with **Alt+1** and **Editor** with **Alt+2**. **Alt+Left** and **Alt+Right** also switch workspaces. Editor keeps your draft and undo history while you view a run. The model outline lists nested Soma declarations. Filter them by name or select one to jump to its line.

Use **New** to create a `.somaproj` from the cell division example. **Open**, **Save**, and **Save as** are in the top toolbar. **Settings** switches between the light and dark themes and saves the viewport's **Skybox** preference. Choose **Off** for a solid backdrop, **Studio** for a muted environment, or **Light** for a pale one. You can save incomplete drafts and use **Validate** to see source errors in the editor.

Choose a bundled example and select a condition when available. **Preview placement** shows seeded populations and named regions. **Run model** or **Ctrl+Enter** validates the draft and switches to Simulation when the model is ready. Watch the step counter in the experiment bar or use **Stop** to cancel. Use **Play** to start playback, drag to orbit, scroll to zoom, or use **Fit cells** to center the colony.

In Simulation, use the timeline to scrub sampled steps. Select an exported **Field** and an X, Y, or Z plane to inspect concentrations. Field colors use one scale across the run, and arrested cells appear darker than other cells in their population. Use **Show regions** to toggle authored outlines.

The viewport has isometric, perspective, and axis-aligned views. Filter cells by population, arrest state, diameter, or region. Inspect a cell by its stable ID, use the ruler between two sampled points, or inspect a field node's concentration and gradient. Change the field palette, opacity, slice, and display range independently of the underlying values.

Models with a `MEASUREMENTS` block open their saved charts in the left panel. The chart builder supports time-series lines, points, bars, tables, and paired scatter plots. Use **Save PNG** to export the current view with an optional transparent background, or include the recorded analysis charts. [Measurement syntax](docs/development/soma-language.md#measurements)

For ParaView, open `vtk/cells.pvd` and the `vtk/field-*.pvd` collection for each exported field. Studio reads the same full-resolution snapshots. See [verification and packaging](docs/verification.md) for tests and build commands.

## Documentation

Start with the [documentation index](docs/README.md) or go straight to the [first engine task](docs/development/first-engine-task.md).

- [Soma model authoring](docs/development/soma-language.md)
- [Portable projects](docs/development/soma-project.md)
- [BioDynaMo to SomaSim porting guide](docs/research/biodynamo.md)
- [MVP checklist · v0.1.0 to v1.0.0](docs/MVP_CHECKLIST.md)
- [Repository layout](docs/architecture.md)
- [Cell division and contact measurements](docs/engine/cell-division.md)
- [Oxygen-limited growth measurements](docs/engine/oxygen.md)

The examples are illustrative biological models with uncalibrated parameters.
