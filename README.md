# Soma Simulation Studio

<div align="center">

<p align="center">
  <img src="https://img.shields.io/badge/Verified-Fedora_x86--64-294172?style=for-the-badge&amp;logo=fedora&amp;logoColor=white" alt="Verified on Fedora x86-64">
  <img src="https://img.shields.io/badge/Version-1.0.0-238636?style=for-the-badge" alt="Source version 1.0.0">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0--only-238636?style=for-the-badge" alt="GPL-3.0-only license"></a>
  <a href="docs/README.md"><img src="https://img.shields.io/badge/Documentation%20Hub-0969DA?style=for-the-badge&amp;logo=mdbook&amp;logoColor=white" alt="Open the SomaSim documentation hub"></a>
</p>

<p>SomaSim is a desktop and command-line simulator for agent-based biological models.</p>

<p align="center">
  <a href="#features">Features</a> •
  <a href="#showcase">Showcase</a> •
  <a href="#quick-start">Quick Start</a> •
  <a href="#development">Development</a> •
  <a href="#guides">Guides</a>
</p>

</div>

---

## Features

- 📝 Edit one `.soma` model per `.somaproj` with offline completion and diagnostics.
- 🧫 Simulate growth, division, movement, cell interactions, and responses to soluble fields with the shared Rust engine.
- 📊 Inspect runs in 3D, compare conditions, and export CSV counts and VTK datasets.

## Showcase

Try founder division, nutrient-limited bacteria in a kidney region, or the Assignment 2 tumor experiment from the bundled examples. Each uses illustrative parameters.

## Quick start

Install Node.js, pnpm, and the [Tauri platform prerequisites](https://v2.tauri.app/start/prerequisites/). Then run these commands from the checkout.

```sh
pnpm --dir apps/desktop install --frozen-lockfile
pnpm --dir apps/desktop tauri dev
```

Select **Cell division** and click **Run model**. See the [release guide](docs/release.md) for the Fedora installer and CLI.

## Development

| Need | Command |
| --- | --- |
| Check formatting | `cargo fmt --all --check` |
| Run release tests | `cargo nextest run --locked --release --workspace` |
| Build the frontend | `pnpm --dir apps/desktop run build` |

See the [verification guide](docs/verification.md) for linting, Rustdoc, scientific fixtures, and packaging.

## Guides

Choose a guide by task, or browse the complete [documentation hub](docs/README.md):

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
