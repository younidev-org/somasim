<p align="center">
  <img src=".github/workflows/assets/soma-simulator-studio-banner.png"
       alt="SomaSim Studio Banner"
       width="100%">
</p>
SomaSim Studio is an agent-based biological simulator for cells and populations. Its Rust engine models growth, division, movement, cell interactions, and oxygen-dependent arrest and survival. The CLI and Studio run the same YAML models and produce viewer snapshots, CSV counts, and VTK datasets.

The planned Studio workflow combines a Monaco editor for one `.soma` model per project, user-authored tissue microenvironments, the Rust biological engine, vtk.js playback, and VTK export. See the [MVP checklist](docs/MVP_CHECKLIST.md).

## Run a simulation

Install Rust and run these commands from the repository root.

```sh
cargo build --locked --release -p somasim-cli
mkdir -p runs
target/release/somasim run models/cell-division runs/division
target/release/somasim run models/tumor-spheroid runs/tumor-normal --condition normal
target/release/somasim run models/tumor-spheroid runs/tumor-reduced --condition reduced
```

Each run needs a fresh output directory. If you omit the condition, SomaSim uses the first one in `experiment.yaml`. Run `somasim validate MODEL_DIR` to check a model, `somasim inspect RUN_DIR --logs` for its status and log, or `somasim stop RUN_DIR` from another terminal to cancel. The Git-ignored `runs/` directory can contain logs with local paths.

## Launch Studio

Install Node.js, pnpm, and the [Tauri platform prerequisites](https://v2.tauri.app/start/prerequisites/).

```sh
pnpm --dir apps/desktop install --frozen-lockfile
pnpm --dir apps/desktop tauri dev
```

Choose **Cell division**, **Oxygen-limited spheroid**, or **Tumor spheroid**. Select a condition when available, then choose **Run model** and **Play**. Drag to orbit, scroll to zoom, and use **Fit cells** to center the colony. Use **Model editor** to copy, edit, or open YAML models. Use **Run files** to reopen a saved run or open its exports.

For ParaView, open `vtk/cells.pvd` and, on active-oxygen runs, `vtk/oxygen.pvd`. ParaView is an optional analysis tool. See [verification and packaging](docs/verification.md) for tests and build commands.

## Documentation

Start with the [documentation index](docs/README.md) or go straight to the [first engine task](docs/development/first-engine-task.md).

- [Model authoring and biological rules](docs/model.md)
- [BioDynaMo to SomaSim porting guide](docs/research/biodynamo.md)
- [MVP checklist · v0.1.0 to v1.0.0](docs/MVP_CHECKLIST.md)
- [Repository layout](docs/architecture.md)
- [Cell division and contact measurements](docs/engine/cell-division.md)
- [Oxygen-limited growth measurements](docs/engine/oxygen.md)

The examples are illustrative biological models with uncalibrated parameters.
