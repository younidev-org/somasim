# Third-party notices

[< Back to SomaSim Studio](../README.md) • [Documentation Hub](README.md)

SomaSim is distributed under GPL-3.0-or-later. The Studio package includes the full SomaSim license in `LICENSE`.

| Bundled component | License declared by upstream |
| --- | --- |
| [Monaco Editor](https://github.com/microsoft/monaco-editor) 0.52.2 | MIT |
| [vtk.js](https://github.com/Kitware/vtk-js) 38.0.4 | BSD-3-Clause |
| [React and React DOM](https://github.com/facebook/react) 18.3.1 | MIT |
| [Tauri](https://github.com/tauri-apps/tauri) and its JavaScript API | MIT OR Apache-2.0 |

Upstream license texts for the directly bundled frontend packages and Monaco's third-party notices are included under `licenses/` beside this file in the installer payload. The exact resolved dependency versions are listed in `Cargo.lock` and `apps/desktop/pnpm-lock.yaml` in the corresponding source checkout. Individual dependency sources carry their copyright and license texts. The BioDynaMo comparison and provenance of the engine's reference equations are documented in `docs/research/biodynamo.md`.

GTK and WebKitGTK come from the operating system. ParaView is a separately installed application for opening exports.
