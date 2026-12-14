<h1 align="center">
  <img src=".github/assets/somasim-banner.png" alt="SomaSim, agent-based biological simulation" width="100%">
</h1>

<div align="center">

<p align="center">
  <img src="https://img.shields.io/badge/Verified-Fedora_x86--64-294172?style=for-the-badge&amp;logo=fedora&amp;logoColor=white" alt="Verified on Fedora x86-64">
  <a href="https://github.com/younidev-org/somasim/releases/latest"><img src="https://img.shields.io/github/v/release/younidev-org/somasim?style=for-the-badge&amp;color=238636" alt="Latest SomaSim release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0--or--later-238636?style=for-the-badge" alt="GPL-3.0-or-later license"></a>
  <a href="docs/README.md"><img src="https://img.shields.io/badge/Documentation%20Hub-0969DA?style=for-the-badge&amp;logo=mdbook&amp;logoColor=white" alt="Open the SomaSim documentation hub"></a>
</p>

<p>Write biological models in Soma, run them with the Rust engine, and inspect the results in Studio or ParaView.</p>

<p align="center">
  <a href="#features">Features</a> •
  <a href="#showcase">Showcase</a> •
  <a href="https://github.com/younidev-org/somasim/releases/latest">Download</a> •
  <a href="#quick-start">Build from source</a> •
  <a href="#development">Development</a> •
  <a href="#guides">Guides</a>
</p>

</div>

---

## Features

- Edit one `.soma` model per `.somaproj` with offline completion and diagnostics.
- Simulate growth, division, movement, cell interactions, and responses to soluble fields with the shared Rust engine.
- Inspect saved runs in 3D, compare conditions, and export CSV counts and VTK datasets.

## Showcase

The figures use source and saved results from the bundled SomaSim projects. The models use illustrative parameters.

### Write a model in the Soma editor

Open a `.soma` file or a portable `.somaproj` archive. The editor provides syntax highlighting, context-aware completion, built-in help, a searchable model outline, and validation diagnostics. Use **Ctrl+Space** for suggestions and **Ctrl+Enter** to validate and run the draft.

![Soma source defining bacterial growth, nutrient uptake, founder placement, and two supply conditions](docs/assets/showcase/soma-source.png)

Soma declarations describe cells, spatial regions, fields, populations, and experiment conditions in one file. Authored rules can read local observations, update agent state, act on neighbors, and move along a field gradient. [Soma model guide](docs/guides/soma-language.md) · [Kidney model source](examples/projects/bacteria-kidney/model.soma)

### Run and inspect a 3D simulation

Preview founder positions, select a condition, and run the model. In playback, scrub the timeline, orbit or switch views, filter cells, inspect an agent by its stable ID, or measure a distance with the ruler. The founder run goes from **1 to 128 cells in 120 minutes**. [Founder division project](examples/projects/cell-division)

![Final founder colony and sampled cell counts over 120 minutes](docs/assets/showcase/division.png)

### Slice a concentration field

Select a field, choose an **X**, **Y**, or **Z** plane, and move the slice through the grid. Adjust the palette, opacity, and concentration range, or probe a saved grid value and gradient. These planes compare nutrient at **Z = 0 µm** and **12 minutes**, on the same concentration scale. The outline marks the authored kidney region. [Kidney project](examples/projects/bacteria-kidney)

![Nutrient concentration at the same Z plane for supplied and unsupplied runs with a shared 0–40 micromolar scale](docs/assets/showcase/nutrient-plane.png)

### Compare conditions and chart measurements

**Compare saved runs** aligns samples by elapsed time. The kidney colony reaches **192 cells with nutrient supply** and **24 without it** at minute 12.

![Supplied bacteria in the kidney region and sampled cell counts for both conditions](docs/assets/showcase/kidney.png)

Use `MEASUREMENTS` to define population counts, filtered counts, and regional field means. Studio can display the saved values as time series, tables, or paired scatter plots. These two declarations come from the [Assignment 2 model](examples/projects/assignment-2/model.soma).

```soma
MEASUREMENTS:
    Count cancer In Environment
    Mean oxygen In tumor_mask
```

![Two authored measurements from the untreated tumor run showing live cancer cells and mean oxygen over seven days](docs/assets/showcase/measurements.png)

### Export results and automate runs

Save the viewport or analysis panels as a PNG. Open `vtk/cells.pvd` and `vtk/field-*.pvd` in ParaView for time-series analysis, or use `results/counts.csv` for sampled counts. The CLI can validate and run the same projects, select CPU workers, and batch conditions and seeds. [Studio guide](docs/guides/studio.md) · [CLI and batch examples](docs/engine/parallel-execution.md)

## Quick start

Fedora x86-64 is the verified installer target. Download the installer from the [latest release](https://github.com/younidev-org/somasim/releases/latest). See the [release guide](docs/release.md) for installation and CLI usage.

To build Studio from source, install Rust, Node.js 24, pnpm 12.7.0, and the [Tauri platform prerequisites](https://v2.tauri.app/start/prerequisites/). Run these commands from the checkout.

```sh
pnpm --dir apps/desktop install --frozen-lockfile
pnpm --dir apps/desktop tauri dev
```

Select **Cell division** and click **Run model**.

## Development

| Need | Command |
| --- | --- |
| Check formatting | `cargo fmt --all --check` |
| Run release tests | `cargo nextest run --locked --release --workspace` |
| Build the frontend | `pnpm --dir apps/desktop run build` |

See the [verification guide](docs/verification.md) for linting, Rustdoc, scientific fixtures, and packaging.

## Guides

Choose a guide by task or browse the [documentation hub](docs/README.md).

| Task | Guide |
| --- | --- |
| Edit, simulate, inspect, and export | [Using Studio](docs/guides/studio.md) |
| Write a model or move a project | [Soma language](docs/guides/soma-language.md) · [Project format](docs/guides/soma-project.md) |
| Control CPU workers or run batches | [Multicore execution](docs/engine/parallel-execution.md) |
| Explore the engine | [Architecture](docs/architecture.md) · [World transition](docs/engine/world-transition.md) |

## Tech stack

<a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-000000?style=for-the-badge&amp;logo=rust&amp;logoColor=white" alt="Rust"></a>
<a href="https://tauri.app/"><img src="https://img.shields.io/badge/Tauri-24C8DB?style=for-the-badge&amp;logo=tauri&amp;logoColor=black" alt="Tauri"></a>
<a href="https://react.dev/"><img src="https://img.shields.io/badge/React-149ECA?style=for-the-badge&amp;logo=react&amp;logoColor=white" alt="React"></a>
<a href="https://microsoft.github.io/monaco-editor/"><img src="https://img.shields.io/badge/Monaco_Editor-0065A9?style=for-the-badge" alt="Monaco Editor"></a>
<a href="https://kitware.github.io/vtk-js/"><img src="https://img.shields.io/badge/vtk.js-0B6EA8?style=for-the-badge" alt="vtk.js"></a>

---

## License

Distributed under the [GNU General Public License v3.0 or later](LICENSE).
