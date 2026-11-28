SomaSim Studio is an agent-based biological simulator for cells and populations. Its Rust engine models growth, division, movement, cell interactions, and oxygen-dependent arrest and survival. The CLI and Studio run the same `.soma` models and `.somaproj` projects and produce viewer snapshots, CSV counts, and VTK datasets.

The planned Studio workflow combines a Monaco editor for one `.soma` model per project, user-authored tissue microenvironments, the Rust biological engine, vtk.js playback, and VTK export. See the [MVP checklist](docs/MVP_CHECKLIST.md).

## Launch Studio

Install Node.js, pnpm, and the [Tauri platform prerequisites](https://v2.tauri.app/start/prerequisites/).

```sh
pnpm --dir apps/desktop install --frozen-lockfile
pnpm --dir apps/desktop tauri dev
```

Switch to **Simulation** with **Alt+1** and **Editor** with **Alt+2**. **Alt+Left** and **Alt+Right** also switch workspaces. Editor keeps your draft and undo history while you view a run. The model outline lists nested Soma declarations. Filter them by name or select one to jump to its line.

Use **Browse…** in the project, screenshot, and saved-run dialogs to select files and folders in the system picker. The path fields also accept pasted paths. In **Run files**, **Open VTK exports** reveals the run’s original exports in the file manager. **Copy VTK exports…** lets you choose a destination and creates a new folder with the datasets and their time-series indexes.

Use **New** to create a `.somaproj` from the cell division example. **Open**, **Save**, and **Save as** are in the top toolbar. **Settings** switches between the light and dark themes and saves the viewport's **Skybox** preference. Choose **Off** for a solid backdrop, **Studio** for a muted environment, or **Light** for a pale one. You can save incomplete drafts and use **Validate** to see source errors in the editor.

Choose a bundled example and select a condition when available. **Preview placement** shows seeded populations and named regions. **Run model** or **Ctrl+Enter** validates the draft and switches to Simulation when the model is ready. Watch the step counter in the experiment bar or use **Stop** to cancel. Use **Play** to start playback, drag to orbit, scroll to zoom, or use **Fit cells** to center the colony.

The empty Simulation workspace offers direct actions to run the current model, preview its founders, or open a saved run with the file picker. Use **Outline** in the editor header to make more room for source, and **Field display** to adjust palette, opacity, and concentration range without resizing the viewer.

In the Soma editor, type to get suggestions or press **Ctrl+Space** to open them on demand. Suggestions follow the enclosing block and include matching fields, regions, conditions, agent types, and local names from the model. Hover over a built-in to read its help. Completion and help work offline, including in incomplete drafts.

The viewport has isometric, perspective, and axis-aligned views. Filter cells by population, arrest state, diameter, or region. Inspect a cell by its stable ID, use the ruler between two sampled points, or inspect a field node's concentration and gradient. Change the field palette, opacity, slice, and display range independently of the underlying values.

For runs with a `MEASUREMENTS` block, use **+ Panel → Measurements** to open the saved charts. The chart builder supports time-series lines, points, bars, tables, and paired scatter plots. Use **Save PNG** to export the current view with an optional transparent background, or include the open analysis panels. [Measurement syntax](docs/development/soma-language.md#measurements)

For ParaView, open `vtk/cells.pvd` and the `vtk/field-*.pvd` collection for each exported field. Studio reads the same full-resolution snapshots. See [verification and packaging](docs/verification.md) for tests and build commands.

## Documentation

Start with the [documentation index](docs/README.md) or go straight to the [first engine task](docs/development/first-engine-task.md).

- [Soma model authoring](docs/development/soma-language.md)
- [Portable projects](docs/development/soma-project.md)
- [Multicore execution and CLI batch runs](docs/development/parallel-execution.md)
- [BioDynaMo to SomaSim porting guide](docs/research/biodynamo.md)
- [MVP checklist · v0.1.0 to v1.0.0](docs/MVP_CHECKLIST.md)
- [Repository layout](docs/architecture.md)
- [Cell division and contact measurements](docs/engine/cell-division.md)
- [Oxygen-limited growth measurements](docs/engine/oxygen.md)

The examples are illustrative biological models with uncalibrated parameters.
