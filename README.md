<h1 align="center">SomaSim</h1>

<div align="center">

<img src="docs/assets/brand/somasim-studio-banner.jpg" alt="SomaSim Studio — agent-based biological simulation" width="100%">

<p align="center">
  <img src="https://img.shields.io/badge/Verified-Fedora_x86--64-294172?style=for-the-badge&amp;logo=fedora&amp;logoColor=white" alt="Verified on Fedora x86-64">
  <img src="https://img.shields.io/badge/Version-1.0.0-238636?style=for-the-badge" alt="Source version 1.0.0">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0--only-238636?style=for-the-badge" alt="GPL-3.0-only license"></a>
  <a href="docs/README.md"><img src="https://img.shields.io/badge/Documentation%20Hub-0969DA?style=for-the-badge&amp;logo=mdbook&amp;logoColor=white" alt="Open the SomaSim documentation hub"></a>
</p>

<p>Write biological models in Soma, run them with the Rust engine, and inspect the results in Studio or ParaView.</p>

<p align="center">
  <a href="#features">Features</a> •
  <a href="#showcase">Showcase</a> •
  <a href="docs/release.md">Install</a> •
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

The images below visualize cell positions and recorded counts from bundled SomaSim runs. The examples use illustrative parameters.

### Founder cell division

![Saved cell positions at minute 120 and a count plot showing growth from 1 to 128 cells](docs/assets/showcase/division.png)

[Open the cell division example](examples/projects/cell-division)

### Bacteria in a kidney region

![Supplied bacteria at minute 12 and a count plot comparing 192 supplied cells with 24 unsupplied cells](docs/assets/showcase/kidney.png)

[Open the kidney example](examples/projects/bacteria-kidney)

## Quick start

Fedora x86-64 is the verified installer target. See the [release guide](docs/release.md) for downloads, installation, and CLI usage.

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
| Edit, simulate, inspect, and export | [Using Studio](docs/studio.md) |
| Write a model or move a project | [Soma language](docs/development/soma-language.md) · [Project format](docs/development/soma-project.md) |
| Control CPU workers or run batches | [Multicore execution](docs/development/parallel-execution.md) |
| Explore the engine and roadmap | [Architecture](docs/architecture.md) · [MVP checklist](docs/MVP_CHECKLIST.md) |

## Tech stack

<a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-000000?style=for-the-badge&amp;logo=rust&amp;logoColor=white" alt="Rust"></a>
<a href="https://tauri.app/"><img src="https://img.shields.io/badge/Tauri-24C8DB?style=for-the-badge&amp;logo=tauri&amp;logoColor=black" alt="Tauri"></a>
<a href="https://react.dev/"><img src="https://img.shields.io/badge/React-149ECA?style=for-the-badge&amp;logo=react&amp;logoColor=white" alt="React"></a>
<a href="https://microsoft.github.io/monaco-editor/"><img src="https://img.shields.io/badge/Monaco_Editor-0065A9?style=for-the-badge" alt="Monaco Editor"></a>
<a href="https://kitware.github.io/vtk-js/"><img src="https://img.shields.io/badge/vtk.js-0B6EA8?style=for-the-badge" alt="vtk.js"></a>

---

## License

Distributed under the [GNU General Public License v3.0 only](LICENSE).

[Studio logo](docs/assets/brand/somasim-studio-logo.png) · [Repository banner](docs/assets/brand/somasim-studio-banner.jpg)
