# SomaSim MVP checklist · v0.1.0 to v1.0.0

SomaSim is an agent-based biological simulator. The MVP is a NetLogo-style desktop workbench. A user writes a `.soma` project in Studio, defines cell populations and a tissue microenvironment, runs the Rust engine, inspects the results with vtk.js, and opens full-resolution VTK exports in ParaView. Environmental fields support biological processes such as oxygen-dependent growth and survival. The engine scope is a selective Rust reimplementation of BioDynaMo's CPU agent architecture and mechanisms for three-dimensional spherical cells.

The full pipeline is **Monaco editor and project files → parser and diagnostics → typed model and validation → resolved experiment → Rust engine → run results → vtk.js playback and VTK export**. The CLI uses the same parser, validator, and runtime. The core consumes typed numerical inputs and emits state snapshots. File I/O, parsing, graphics, and exports stay outside it. Use YAML models as executable fixtures while the language is under construction. At v1.0.0, users author and run only `.soma` projects, with `soma.toml` for project metadata. Activate scaffold files as their milestones begin. Keep GPU simulation, distributed execution, arbitrary user code, detailed molecular chemistry, and non-spherical contact outside the MVP.

## Studio workflow and modeling scope

1. Create a project and edit `.soma` in a bundled Monaco editor. Navigate project files, see source diagnostics, and save a reproducible model.
2. Declare or import cell types and their behaviors. Seed user-defined tumor, bacterial, and other supported populations into named regions.
3. Define the microenvironment in code. Set physical bounds, named geometric regions, environmental field values and sources, and boundary conditions. The same cell model can run against different user-defined environments. Lung and kidney tissue regions serve as authored examples, with geometry and parameters supplied explicitly.
4. Choose an experiment and condition. Validate and run the project, monitor progress, and cancel when needed.
5. Replay cells, region overlays, and field slices in vtk.js. Compare population counts and field measurements across conditions. Export full-resolution cell, field, and region data from the Rust runtime for ParaView.

For the MVP, represent tissue microenvironments as bounded 3D domains with named box and sphere regions. Define how overlapping regions are resolved and where populations may seed. Document the boundaries and parameters of each illustrative tissue model. Model bacteria with spherical agents for the first release and document the geometric approximation.

## Extension and release gates

Use the [architecture extension contracts](architecture.md#where-changes-belong) to decide whether a request belongs in model data, a new biological mechanism, a numerical method, or an output adapter. Each milestone should produce an independently verifiable slice through the relevant layers. Follow the [mechanism checklist](architecture.md#contract-for-adding-a-mechanism) when introducing a new operation.

- **Model reuse.** A new named population, field, or region that uses supported rules can be expressed in project data and run through the shared pipeline.
- **Mechanism evidence.** A new rule or solver has an isolated expected result, a composition test where applicable, and a documented compatibility decision for changes to existing behavior. Use the [frozen baseline](development/baseline.md) for behavior-preserving changes.
- **Saved runs.** Version authored source and persisted results independently. Record the effective configuration and engine version for replay. A reader either supports a recorded format or reports an actionable version error.
- **Tooling.** Use the existing implementation and verification tools for each milestone. Add optional libraries when the feature that needs them has an acceptance case.

## v0.1.0 — Establish the working baseline

Use the [frozen engine baseline](development/baseline.md) to verify behavior-preserving changes.

- [x] Run the existing YAML fixtures from the CLI and replay them in Studio through the same Rust runtime.
- [x] Record full-resolution cell data, active oxygen grids, CSV counts, and run metadata. Check the VTK files in ParaView.
- [x] Create the source and project scaffolding. Record the ownership and activation rules in the [repository layout](architecture.md).
- [x] Freeze representative input fixtures, output manifests, and repeatability tolerances.
- [x] Record the commands and host configuration needed to reproduce benchmarks. Keep generated results and private paths out of Git.

## v0.2.0 — Study BioDynaMo and specify the Rust subset

- [x] Verify the pinned BioDynaMo revision, LICENSE, and NOTICE. Keep the source checkout outside the runtime dependency graph.
- [x] Trace the six subsystems below. Record upstream entry points, ownership, update order, equations and units where applicable, boundary behavior, and corresponding test cases. Define the Rust subset and its acceptance checks in the [porting guide](research/biodynamo.md).
- [x] Specify the analytic checks and [matched comparison procedure](research/biodynamo.md#cross-engine-comparison-procedure). Run the matched comparisons when porting each mechanism.
- [x] Verify the existing Rust contract with founder division, mixed-population interactions, and two-field signaling. Use BioDynaMo’s separation of storage, scheduling, behavior, spatial queries, mechanics, and continua as the reference for the [Rust engine structure](architecture.md#biological-engine-design).

| Subsystem | Upstream study | Rust implementation and acceptance |
| --- | --- | --- |
| Agent identity and ownership | Study agent UIDs, handle lookup, resource-manager add/remove, and execution-context commits. [Agent storage](https://github.com/BioDynaMo/biodynamo/tree/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/agent) · [Resource manager](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/resource_manager.cc) | Keep stable IDs independent of array slots. Test birth, deletion, stale lookup, population inheritance, and empty worlds. |
| Scheduling and seeded randomness | Trace `Scheduler::Execute` through pre-, main-, and post-operations and execution-context teardown. Inspect seeding and random distribution helpers. [Scheduler](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/scheduler.cc) · [Execution contexts](https://github.com/BioDynaMo/biodynamo/tree/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/execution_context) · [Random](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/util/random.h) | Define a fixed step schedule, visibility of births and deaths, and seeded ordering. Test snapshot timing and replay of an identical run. |
| Spatial queries and mechanics | Inspect uniform-grid neighbor enumeration, `InteractionForce::Calculate`, spherical cell displacement, and the mechanics operation. [Uniform grid](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/environment/uniform_grid_environment.cc) · [Interaction force](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/interaction_force.cc) · [Mechanics operation](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/operation/mechanical_forces_op.h) | Reimplement the selected spherical force law and displacement integration. Test separation, any selected adhesion, symmetry, coincident centers, wall handling, mixed radii, and indexed queries against brute force. |
| Cell behavior and division | Study behavior execution and inheritance, `Cell::Divide`, and division events. [Behaviors](https://github.com/BioDynaMo/biodynamo/tree/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/behavior) · [Cell](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/agent/cell.h) | Implement composable movement, growth, division, arrest, death, and local interaction rules. Test volume conservation, daughter placement, thresholds, event conflicts, and rule inheritance. |
| Environmental fields | Trace grid indexing, field initialization, Euler diffusion, decay, boundaries, and cell uptake or secretion hooks. [Grid](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/diffusion/diffusion_grid.cc) · [Euler solver](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/diffusion/euler_grid.cc) | Implement the supported grid and boundary rules in Rust. Test uniform preservation, 3D spread, positivity, stability, and cell-field exchange with explicit units. |
| Observations and export | Trace sampling and metadata in the ParaView adaptor and grid and agent writers. [Visualization sources](https://github.com/BioDynaMo/biodynamo/tree/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/visualization/paraview) | Take a typed snapshot at the documented step boundary. Check timestamps, IDs, units, coordinate order, and values across viewer, CSV, and VTK output. |

## v0.3.0 — General Rust agent engine

- [x] Define the [mathematical agent model](architecture.md#mathematical-agent-model) for each currently implemented mechanism. Specify local observations, cell state, actions, the world transition, units, and seeded randomness. Verify observations and actions in isolated tests before evaluating a full colony. [Equations and test coverage](development/world-transition.md#mathematical-specification)
- [x] Separate world state, agent storage, rule configuration, and step scheduling. Document the [phase and mutation contract](development/world-transition.md#phase-and-mutation-contract) for each operation.
  - [x] Extract cell identity and the current step schedule. Verify birth and removal timing and byte-identical baseline results. [First engine task](development/first-engine-task.md)
  - [x] Put the colony, fields, and completed-step index under one Rust world. Sample them together in the runtime and verify the frozen exports.
  - [x] Isolate the current contact solver and keep engine test bodies under `crates/core/tests/`. Document [where each operation and its checks belong](development/world-transition.md#source-and-test-layout).
- [x] Support typed populations and stable IDs with staged additions and removals. Preserve deterministic outcomes for the supported single-threaded scheduler. [Identity and phase contract](development/world-transition.md#phase-and-mutation-contract)
- [x] Specify domain and sphere boundary semantics. Implement named regions with membership queries and seeding constraints. Compare spatial queries against brute force with randomized and adversarial fixtures.
  - [x] Support named box and sphere regions and validate seed placement within them. [Microenvironment regions](model.md#microenvironment-regions)
  - [x] Use Proptest to compare mixed-radius contact candidates against brute force, including coincident centers and bucket boundaries. [Engine tooling](development/world-transition.md#engine-tooling)
- [ ] Port and validate the selected contact equations before replacing the current positional solver. Document retained differences and numerical limits.
- [ ] Compare nearest-node sampling with the pinned BioDynaMo grid-box mapping at interior points, exact boundaries, and domain faces. Record the MVP sampling choice and its consequences for sensing and exchange. If the default changes, verify analytic samples and uptake and record the expected export differences. [Environmental field reference](research/biodynamo.md#5-named-scalar-fields-and-cell-exchange)
- [ ] Exercise empty, sparse, dense, and mixed-radius worlds independently of any biological example.

## v0.4.0 — General biological mechanisms

- [ ] Implement reusable lifecycle and interaction rules with explicit composition, priority, inheritance, and units. Show a composed model with two rules that affect the same cell, and test how those effects combine or take precedence. Verify which rule settings and cell state a daughter receives. [Mechanism contract](architecture.md#contract-for-adding-a-mechanism)
- [ ] Verify that a project can rename and add a field or population, override a library parameter, and run the same supported rules through the existing engine. Check that invalid references or missing required parameters produce diagnostics and that run metadata records the effective configuration.
- [ ] Expose configurable spherical movement, division, and cell fate. Validate force, volume, threshold, and probability behavior in isolated tests.
- [x] Replace the dedicated oxygen grid with named scalar fields. Resolve field names to IDs during validation, and make sampling, uptake, and secretion rules target those IDs. Use oxygen as the first configured field and test a second field with the same solver. Document uptake units and how they depend on discretization.
- [x] Test regional field initialization and sources. Verify that changing a user-authored region can change the field seen by the same population. Cover overlap precedence, units, and empty regions.
- [x] Test a model-defined sender and receiver with two named fields. Verify that release changes the intended field, that the receiver changes state at the declared step, and that the separate field follows its own transport and exchange rules.
- [x] Verify amount-based cellular uptake and secretion across two grid resolutions, including uptake limited by available concentration. [Named fields](model.md#named-fields)
- [ ] Add general acceptance fixtures for founder division, mixed-population interactions, tumor growth in an authored lung tissue region, and bacterial colony growth in an authored kidney tissue region. Use illustrative parameters and record their assumptions.
- [ ] Measure scaling, time-step sensitivity, and peak memory for those fixtures. Publish limitations alongside the numerical contract.
  - [x] Add Criterion benchmarks for contact steps across cell counts and diffusion steps across grid resolutions. [Engine tooling](development/world-transition.md#engine-tooling)
  - [ ] Evaluate Rayon for independent runs when adding seed sweeps. Benchmark within-run parallel diffusion separately and require equivalent results across thread counts before enabling it.

## v0.5.0 — Language and parser

- [ ] Define the first `.soma` grammar for units, cell types, populations, environment, named regions, regional field initialization and sources, conditions, and experiments. Publish examples and diagnostic conventions.
- [ ] Build a lexer, source spans, AST, parser, and actionable syntax diagnostics. Test valid, invalid, incomplete, and ambiguous input.
  - [ ] Use Miette to render the shared source-span diagnostics in the CLI. Keep the structured diagnostics available to Studio for Monaco markers.
- [ ] Lower parsed declarations into the shared model. Validate references, dimensions, physical ranges, numerical stability, and unsupported behavior before execution.
- [ ] Define language-version handling and the diagnostic for a project using an unsupported version. Keep the first grammar focused on declaring supported mechanisms and composing them through the typed model.
- [ ] Show that an equivalent YAML fixture and `.soma` fixture resolve to equivalent engine inputs and produce equivalent runs.

## v0.6.0 — Projects and biological library

- [ ] Define `soma.toml` with an entry point and explicit project-format and library versions. Add a loader for relative source paths, package boundaries, and readable errors.
- [ ] Resolve local imports and bundled library presets offline. Detect missing imports, cycles, duplicate definitions, and invalid paths.
- [ ] Define a small library for spherical cells, tumor growth, bacterial division, and oxygen-dependent behaviors. Users may define their own types and environmental parameters. Document units, provenance, applicability, and overridable parameters for each preset.
- [ ] Create working source projects for cell division, mixed-population interactions, oxygen-limited growth, tumor in a lung tissue region, and bacteria in a kidney tissue region. Test initialization, opening, and relocating a project directory.

## v0.7.0 — End-to-end CLI and scientific output

- [ ] Run project initialization, validation, execution, cancellation, and inspection through the shared runtime. Preserve useful diagnostics and partial run metadata on failure.
- [ ] Capture input files, language, library and engine versions, seed, units, and resolved conditions in each run record. Define a separate result schema version and test reopening a supported older run and reporting an unsupported version.
- [ ] Export cells, fields, and region metadata through the Rust VTK adapter. Round-trip datasets, counts, times, region labels, and geometry in ParaView and validate empty or all-dead snapshots. Verify that Studio and the export refer to the same run ID and simulation time.
- [ ] Test `project → parse → validate → simulate → export → reopen` from a clean checkout without external simulation tools.

## v0.8.0 — NetLogo-style Studio authoring and analysis

- [ ] Package Monaco with the desktop app for offline use. Register `.soma` syntax highlighting and show diagnostics from the shared Rust parser at the correct source ranges. Create and open projects, browse files, and edit and save source. [Monaco Editor](https://github.com/microsoft/monaco-editor)
- [ ] Deliver the first integrated Studio workflow with the founder-cell project. Open it, edit a rule, validate, run, scrub the vtk.js timeline, and export the same run for ParaView.
- [ ] Extend the editor and viewer to preview named tissue regions. Let users edit region geometry, population placements, and environmental field settings in source. Use the same typed model for preview and execution.
- [ ] Render cell glyphs by population and state, show field slices and region overlays, and manage time steps through the run index. Check full-resolution PolyData and ImageData compatibility with vtk.js, including encoding, cell IDs, units, and empty frames. [PolyData reader](https://kitware.github.io/vtk-js/api/IO_XML_XMLPolyDataReader.html) · [ImageData reader](https://kitware.github.io/vtk-js/api/IO_XML_XMLImageDataReader.html)
- [ ] Inspect progress and failures, compare two conditions, reopen saved runs, and export the full run. Confirm vtk.js playback and the ParaView time series agree on time, fields, regions, and cell counts.
  - [ ] Use Polars in results analysis when comparing many saved runs. Group by condition, seed, population, and time and test the summaries against known run outputs.
- [ ] Smoke-test packaged Studio from editing and invalid input recovery through running, playback, and export. Exercise authored tumor and bacterial projects with distinct microenvironments.

## v0.9.0 — Release candidate

- [ ] Run the Nextest workspace suite, formatting, Clippy, pnpm builds, packaged Studio smoke tests, and ParaView readback.
- [ ] Verify the language and run-file contracts, seeded behavior, fixture tolerances, and memory and performance on release builds.
- [ ] Publish install instructions and packages for the platforms verified end to end. Check distribution contents for private paths, credentials, and generated data.
- [ ] Review licenses, notices, documentation, and sample projects. Record known limits and the procedure for reporting issues.

## v1.0.0 — MVP acceptance

- [ ] A user can create a project, write or edit a biological model in `.soma`, validate it, and run an experiment through the CLI or Studio. Retire the public YAML authoring and run paths after equivalent `.soma` fixtures pass.
- [ ] A user can author separate lung and kidney tissue microenvironments in Studio and run tumor and bacterial models in them through the same parser, validator, Rust core, run format, and exports. The founder and mixed-population fixtures use the same pipeline. Scientific tests cover mechanisms independently of the fixtures.
- [ ] Add a named field and a population to an example using supported rules entirely in project data. Confirm CLI and Studio agree on the resolved experiment and that the exported results identify both additions.
- [ ] Run the same cell model in two user-authored microenvironments while keeping its cell rules and seed fixed. Change one environmental parameter and check a predeclared expected effect against an independent test. Run a different cell type through the same pipeline and verify matching simulation times and data in Studio and ParaView.
- [ ] A user can reproduce a seeded run, inspect it with vtk.js in Studio, and open the matching VTK results in ParaView.
- [ ] Tag and publish only after release artifacts, install docs, licenses, and acceptance evidence have been reviewed.
