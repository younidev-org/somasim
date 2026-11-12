# Repository layout

The working YAML path stays available while the language and project layers are built. Empty files mark future ownership. Rust crate scaffolds have no manifests and enter the explicit Cargo workspace only when they have buildable targets. The Studio scaffolds are unreferenced until their views are implemented.

```text
crates/
  language/src/             .soma grammar, tokens, AST, parser, and model lowering
  project/src/              Project manifest, imports, and library resolution
  model/src/                Typed cells, microenvironment regions, units, and experiments
  validator/src/            Cross-reference, unit, and numerical validation
  core/src/                 Agent storage, step schedule, biology, mechanics, and fields
  runtime/src/              Run supervision, provenance, snapshots, and VTK export
  cli/src/                  Project and simulation commands
apps/
  desktop/src/              Monaco editor, experiment controls, vtk.js playback, and comparison
  desktop/src-tauri/src/    Native desktop bridge to shared Rust services
library/
  cells/                    Versioned tumor, bacterial, and other cell definitions and presets
  fields/                   Biological environmental field definitions
examples/projects/          Authored .soma project examples
models/                     Executable YAML fixtures
schemas/                    YAML model schemas
tests/fixtures/             Parser and independent engine fixtures
docs/
  engine/                   Numerical behavior and measurements
  research/                 Source-level engine port notes
  MVP_CHECKLIST.md          Release milestones and acceptance checks
```

`language` lowers source into `model`, and `project` supplies project files and bundled presets. The validator resolves rules and checks inputs before the runtime constructs the engine. Both entry points use the runtime to execute runs. The runtime writes results from the core's typed snapshots. Studio uses those results for playback and comparison.

## Studio and scientific output

Monaco edits the project source and displays diagnostics supplied by the Rust language layer. The project defines populations, named tissue regions, environmental fields, and experiments. A user can reuse a population definition across environments by importing it into a different project or selecting a different configured environment. The engine resolves the same typed geometry and field inputs for CLI and Studio runs.

The run index is the common timeline for Studio and scientific exports. vtk.js renders cells, region outlines, and field slices for the selected snapshot. Rust writes full-resolution VTK datasets and time-series indexes for ParaView. The CLI can run and export the project independently of the editor and viewer. Use the [MVP checklist](MVP_CHECKLIST.md) for implementation and acceptance gates.
