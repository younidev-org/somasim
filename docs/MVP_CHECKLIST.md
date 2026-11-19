# SomaSim development checklist · v0.1.0 to v1.0.0

SomaSim is an agent-based biological simulator. The MVP is a NetLogo-style desktop workbench. A user writes a `.soma` project in Studio, defines cell populations and a tissue microenvironment, runs the Rust engine, inspects the results with vtk.js, and opens full-resolution VTK exports in ParaView. Environmental fields support biological processes such as oxygen-dependent growth and survival. The engine scope is a selective Rust reimplementation of BioDynaMo's CPU agent architecture and mechanisms for three-dimensional spherical cells.

The full pipeline is **Monaco editor and one `.soma` document → parser and diagnostics → typed model and validation → resolved experiment → Rust engine → run results → vtk.js playback and VTK export**. The CLI uses the same parser, validator, and runtime. The MVP supports both sequential and multicore CPU execution of an individual simulation. The core consumes typed numerical inputs and emits state snapshots. File I/O, parsing, graphics, and exports stay outside it. Public model inputs use `.soma` or `.somaproj`. Scientific fixtures use authored Soma and run through the public model loader. At v1.0.0, each authored project is a `.somaproj` archive containing one `.soma` model and a `soma.toml` metadata manifest. Activate scaffold files as their milestones begin. Keep GPU simulation, distributed execution, arbitrary user code, detailed molecular chemistry, and non-spherical contact outside the MVP.

## Studio workflow and modeling scope

1. Create a project and edit its `.soma` model in a bundled Monaco editor. See source diagnostics and save a reproducible model.
2. Declare cell types and their behaviors in the model file. Seed user-defined tumor, bacterial, and other supported populations into named regions.
3. Define the microenvironment in code. Set physical bounds, named geometric regions, environmental field values and sources, and boundary conditions. The same cell model can run against different user-defined environments. Lung and kidney tissue regions serve as authored examples, with geometry and parameters supplied explicitly.
4. Choose an experiment and condition. Validate and run the project, monitor progress, and cancel when needed.
5. Replay cells, region overlays, and field slices in vtk.js. Compare population counts and field measurements across conditions. Export full-resolution cell, field, and region data from the Rust runtime for ParaView.

For the MVP, represent tissue microenvironments as bounded 3D domains with named box and sphere regions. Define how overlapping regions are resolved and where populations may seed. Document the boundaries and parameters of each illustrative tissue model. Model bacteria with spherical agents for the first release and document the geometric approximation.

## Extension and release gates

Use the [architecture extension contracts](architecture.md#where-changes-belong) to decide whether a request belongs in model data, a new biological mechanism, a numerical method, or an output adapter. Each milestone should produce an independently verifiable slice through the relevant layers. Follow the [mechanism checklist](architecture.md#contract-for-adding-a-mechanism) when introducing a new operation.

- **Model reuse.** A new named population, field, or region that uses supported rules can be expressed in project data and run through the shared pipeline.
- **Mechanism evidence.** A new rule or solver has an isolated expected result, a composition test where applicable, and a documented compatibility decision for changes to existing behavior. Use the [seeded replay check](development/baseline.md) for behavior-preserving changes.
- **Saved runs.** Version authored source and persisted results independently. Record the effective configuration and engine version for replay. A reader either supports a recorded format or reports an actionable version error.
- **Tooling.** Use the existing implementation and verification tools for each milestone. Add optional libraries when the feature that needs them has an acceptance case.

## v0.1.0 — Establish the working baseline

Use the [seeded Soma replay](development/baseline.md) to verify behavior-preserving changes.

- [x] Run authored fixtures from the CLI and replay them in Studio through the same Rust runtime.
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

## v0.3.0 — Sequential engine, mechanics, and transport

- [x] Define the [mathematical agent model](architecture.md#mathematical-agent-model) for each currently implemented mechanism. Specify local observations, cell state, actions, the world transition, units, and seeded randomness. Verify observations and actions in isolated tests before evaluating a full colony. [Equations and test coverage](development/world-transition.md#mathematical-specification)
- [x] Separate world state, agent storage, rule configuration, and step scheduling. Document the [phase and mutation contract](development/world-transition.md#phase-and-mutation-contract) for each operation.
  - [x] Extract cell identity and the current step schedule. Verify birth and removal timing and byte-identical baseline results. [First engine task](development/first-engine-task.md)
  - [x] Put the colony, fields, and completed-step index under one Rust world. Sample them together in the runtime and verify repeatable exports.
  - [x] Isolate the current contact solver and keep engine test bodies under `crates/core/tests/`. Document [where each operation and its checks belong](development/world-transition.md#source-and-test-layout).
- [x] Support typed populations and stable IDs with staged additions and removals. Preserve deterministic outcomes for the supported single-threaded scheduler. [Identity and phase contract](development/world-transition.md#phase-and-mutation-contract)
- [x] Specify domain and sphere boundary semantics. Implement named regions with membership queries and seeding constraints. Compare spatial queries against brute force with randomized and adversarial fixtures.
  - [x] Support named box and sphere regions and validate seed placement within them. [Microenvironment regions](model.md#microenvironment-regions)
  - [x] Use Proptest to compare mixed-radius contact candidates against brute force, including coincident centers and bucket boundaries. [Engine tooling](development/world-transition.md#engine-tooling)
- [x] **Agent lookup and lifecycle.** Add stable-ID lookup for live agents and maintain it at the birth and removal commit boundaries. Test lookup after storage compaction, lookup of removed IDs, and visibility of newborns. Preserve ordered traversal and seeded draw assignment. [Agent ownership reference](research/biodynamo.md#1-world-ownership-and-agent-identity)
- [x] **Spherical pair forces.** Port the selected BioDynaMo repulsion and attraction terms into `core/src/environment/mechanics.rs`. Define contact and interaction radii, coefficients, units, and coincident-center handling. Compare isolated pair forces with analytic and pinned upstream cases before wiring them into the scheduler. [Contact reference](research/biodynamo.md#4-environment-neighbors-and-mechanics)
  - [x] Bundle versioned force coefficients and resolve experiment overrides before stepping. Use the resolved margin for both neighbor lookup and pair forces. Record the effective coefficients and fixed numerical policy. [Experiment settings](model.md#experiment)
- [x] **Force integration.** Accumulate forces against a defined position snapshot and apply displacement in a separate phase. Specify the upstream adherence and displacement-limit behavior included in the port, and record any differences in wall handling or force accumulation. Compare indexed forces with an all-pairs calculation using the chosen cutoff. Verify mixed radii, attraction, repulsion, displacement limits, and cells at walls.
- [x] **Field geometry and exchange.** Compare current nearest-node sampling with the pinned BioDynaMo grid-box mapping at interior points, exact boundaries, and faces. Record the MVP choice for sampling and deposition together. If the default changes, update analytic tests and document expected export differences. [Field reference](research/biodynamo.md#5-named-scalar-fields-and-cell-exchange)
- [x] **Transport boundary policies.** Support fixed concentration and zero normal flux on field boundaries. Keep the boundary policy per field and define its effect on sampling, exchange, and the explicit Euler update. Check stability and nonnegative concentrations. Verify conservation in a sealed grid with sources, sinks, and decay disabled, and verify the prescribed value for a fixed boundary.
- [x] **Engine acceptance.** Exercise empty, sparse, dense, and mixed-radius worlds. Test force and transport separately, then run a coupled seeded fixture. Check repeated runs for identical results on the same build. Record time-step and grid-resolution sensitivity, the valid parameter range, and the intended differences from the prior measurements before selecting new defaults. [Sequential engine acceptance](development/engine-acceptance.md)

## v0.4.0 — Composable cell behaviors and coupled environments

Complete the sequential biological engine needed by the MVP in this milestone. The engine accepts validated, resolved model data and exposes completed world states through the shared runtime. New populations, fields, and environments use supported mechanisms through configuration. Later milestones build authoring, project management, visualization, and multicore execution on these contracts.

Implement and verify the items in order where they depend on earlier contracts. Use authored fixtures to verify the public execution pipeline. Document changes to phase visibility, units, seeded draws, and compatibility in the [world transition guide](development/world-transition.md).

- [x] **Engine boundary.** Define the resolved inputs the engine requires, including typed population and field references, units, time step, seed, limits, mechanics, and ordered rules. Validate references and numerical ranges before constructing a world. Expose typed state and observations without coupling the core to YAML, `.soma`, Studio, or export formats. Exercise the boundary through the runtime with valid and invalid models.
- [x] **Typed behavior composition.** Resolve a population’s ordered behaviors before stepping. In `core/src/behavior.rs` and the scheduler, evaluate them against documented observations and stage typed effects for commit. Define aggregation, precedence, and inheritance. Test competing effects on the same agent, including death versus division and multiple exchanges at one node. [Mechanism contract](architecture.md#contract-for-adding-a-mechanism)
- [x] **Transition and failure contract.** Specify the observation snapshot and commit order for interactions, field responses and exchange, lifecycle, movement, mechanics, and transport. Define how effects combine, which changes newborns and dying cells can observe, and how limited field supply is assigned. Check that rejected steps preserve the last completed world, IDs, fields, and random state, and that a retry follows the documented seeded behavior.
- [x] **Growth, division, and inheritance.** Port configurable parent–daughter volume ratios and division placement from the BioDynaMo spherical cell contract. Keep equal splitting as the existing default. Separate inherited behavior configuration from per-cell state. Verify volume conservation, stable parent identity, daughter placement before contact, and first execution on the next step. [Division reference](research/biodynamo.md#3-behaviors-and-division)
- [x] **Gradient sensing and chemotaxis.** Implement a named-field gradient query and gradient-directed movement. Define units, near-wall differencing, flat-gradient behavior, the per-step movement limit, and composition with random motion and contact. Check zero gradient, known linear gradients, and the response to a source on a later step. [BioDynaMo behaviors](https://biodynamo.github.io/api/annotated.html)
- [x] **Contact and field signaling.** Compose neighbor observations, secretion, uptake, and threshold responses using typed population and field references. Show that local contact and a diffusing signal can affect the same receiver with documented visibility and conflict handling. Verify the same rules with renamed fields and populations.
- [x] Verify that a project can rename and add a field or population, override a library parameter, and run the same supported rules through the existing engine. Check that invalid references or missing required parameters produce diagnostics and that run metadata records the effective configuration.
- [x] Replace the dedicated oxygen grid with named scalar fields. Resolve field names to IDs during validation, and make sampling, uptake, and secretion rules target those IDs. Use oxygen as the first configured field and test a second field with the same solver. Document uptake units and how they depend on discretization.
- [x] Test regional field initialization and sources. Verify that changing a user-authored region can change the field seen by the same population. Cover overlap precedence, units, and empty regions.
- [x] Test a model-defined sender and receiver with two named fields. Verify that release changes the intended field, that the receiver changes state at the declared step, and that the separate field follows its own transport and exchange rules.
- [x] Verify amount-based cellular uptake and secretion across two grid resolutions, including uptake limited by available concentration. [Named fields](model.md#named-fields)
- [x] Add general acceptance fixtures for founder division, mixed-population interactions, tumor growth in an authored lung tissue region, and bacterial colony growth in an authored kidney tissue region. Use illustrative parameters and record their assumptions.
- [x] Measure scaling, time-step sensitivity, and peak memory for those fixtures. Publish limitations alongside the numerical contract.
  - [x] Add Criterion benchmarks for contact steps across cell counts and diffusion steps across grid resolutions. [Engine tooling](development/world-transition.md#engine-tooling)
- [x] **Performance evidence.** Profile release builds of representative sparse and dense fixtures by phase, including mechanics and field transport. Record model, effective settings, host characteristics, repeated timings, peak memory, and output checks. Investigate measured bottlenecks and verify numerical and seeded behavior after any optimization. Keep private paths and generated benchmark results out of Git.
- [x] **Reproducible runs and results.** Persist the resolved configuration, engine version, seed, time step, execution mode, units, and output schema version with each run. Verify that CLI and Studio use the same runtime and produce equivalent scientific results for the same inputs. Reopen results and check timestamps, stable IDs, population identity, and field values against the completed world and VTK export.
- [x] **Sequential engine completion gate.** Run Nextest, Rustdoc, formatting, seeded replay checks, isolated mechanism tests, and the coupled fixtures. Document supported mechanisms, tested parameter ranges, numerical sensitivity, approximation limits, and intentional differences from the pinned BioDynaMo reference. Record unresolved issues and the performance baseline for the v0.9 multicore work. A passing gate establishes the sequential engine foundation for MVP application development.

## v0.5.0 — Versioned language and model lowering

Implementation specification and first vertical slice are described in the [.soma language guide](development/soma-language.md).

- [x] **Language contract.** Define the [v1 grammar, version diagnostics, and examples](../crates/language/README.md) for the supported v0.3 and v0.4 mechanisms.
- [x] **Standalone execution slice.** Parse headerless founder division and a coupled two-field fixture, lower both through the shared model and run them from the CLI. Archive the original source and its language version. Check cell timelines and completed exports across repeated runs.
- [x] **Parsing and diagnostics.**
  - [x] Implement the standalone lexer, spanned syntax tree, and parser. Test valid, malformed, duplicate, incomplete, and Unicode input.
  - [x] Retain the authored timestep span through shared validation. Render unstable transport at that span with Miette in both CLI entry points.
  - [x] Recover from structural errors at siblings and top-level declarations. Report the recovered diagnostics in source order and reject the file before preparing a run.
  - [x] Add related spans for duplicate assignments and declarations within the model file. Preserve original UTF-8 byte ranges for the Monaco adapter.
  - [x] Render lexer, parser, and lowering diagnostics with Miette alongside the mapped numerical diagnostics.
- [x] **Shared semantics for standalone models.** Lower supported declarations into the shared model, check units at lowering, and use the shared validator for references, capability combinations, and numerical stability. Compare `resolved.json`, seeded cell results, and VTK exports for founder division and the coupled field and behavior fixture. Verify the founder model's uniform field and the coupled fixture's two named fields.
- [x] **Language acceptance.** Author a model with two named fields and two populations, rename a declaration and update its references, and verify equivalent results. Break one reference or unit and verify the diagnostic identifies the declaration or use site before execution.

## v0.6.0 — Portable projects and biological templates

See the [portable project guide](development/soma-project.md) for archive format, CLI commands, and template provenance.

A `.somaproj` is a ZIP archive. Its root contains `soma.toml` and one `.soma` model, named `model.soma` in generated projects. The manifest records the project format version, the Soma language version, and the archive-relative model path. Studio opens the archive from its model editor. Keep optional layout data for a later format revision, with parameter-bound sliders, buttons for built-in actions such as Run and Reset, and plot and viewer placement.

- [x] **Project archive and loading.** In `crates/project`, read and save the manifest and model together. Read required ZIP entries directly. Validate the manifest and reject missing or duplicate entries, invalid model paths, corrupt archives, and unsupported versions. Use the existing parser, validator, and runtime for the loaded model.
- [x] **Versioned templates.** Bundle reusable spherical-cell, tumor, bacterial, and oxygen-response definitions. Insert selected definitions into the project’s single model document at authoring time. Document template versions, parameter units, provenance, and applicability. Verify that editing an inserted parameter changes the resolved value.
- [x] **Authored fixtures.** Ship founder division, mixed-population interaction, oxygen-limited growth, tumor in an authored lung environment, and bacteria in an authored kidney environment. Put geometry and parameters in each project’s model file. Verify that projects in different environments can use the same cell definition from a template and record each example’s biological assumptions. [Example projects](../examples/projects/README.md)
- [x] **Project acceptance.** Create a founder `.somaproj`, edit its model, save and reopen it offline, and run it through the CLI. Move the archive and repeat the same run. Compare resolved settings, seeded results, and exports before and after moving it.

## v0.7.0 — Shared run lifecycle and scientific output

- [x] **CLI and runtime contract.** Route project initialization, validation, execution, cancellation, and inspection through shared model and runtime APIs. Test duplicate output directories, invalid input, interrupted execution, and failure after preparation. Preserve diagnostics and meaningful terminal metadata for inspection. [CLI run lifecycle](verification.md#cli-run-lifecycle)
- [ ] **Replay and format compatibility.** Record authored inputs and their resolved parameters, versions, condition, seed, time step, units, and effective execution settings. Version the persisted result schema independently. Verify reopening a supported older run and reporting an unsupported schema version.
- [ ] **Scientific export.** Produce cell PolyData, field ImageData, region metadata, counts, and a time series from the same completed-step snapshots. Check stable IDs, units, dimensions, coordinate ordering, exact times, and empty or all-dead frames. Read back representative exports in ParaView and compare them with the saved viewer data.
- [ ] **Headless acceptance.** From a clean checkout, exercise `project → parse → validate → simulate → export → reopen` with no external simulation engine. Compare repeated runs with the same resolved inputs and seed.

## v0.8.0 — NetLogo-style Studio authoring and analysis

- [ ] **Offline authoring.** Bundle Monaco and register `.soma` syntax and diagnostics. Verify that users can create or open a project and edit and save its model document offline. Check source spans against editor ranges and recover from incomplete input without losing edits. [Monaco Editor](https://microsoft.github.io/monaco-editor/)
- [ ] **Experiment workflow.** Use the shared validator and runtime to preview population placement and named regions, choose a condition, run, inspect progress, and cancel. Verify the same resolved settings through CLI and Studio and recover from an invalid or cancelled run.
- [ ] **Scientific playback.** Render cell populations and state, field slices, and region overlays in vtk.js using the saved run index. Verify empty frames, scrubbing, and full-resolution export compatibility. Open the same run in ParaView and compare IDs, time, field values, geometry, and cell counts. [PolyData reader](https://kitware.github.io/vtk-js/api/IO_XML_XMLPolyDataReader.html) · [ImageData reader](https://kitware.github.io/vtk-js/api/IO_XML_XMLImageDataReader.html)
- [ ] **Run comparison.** Reopen saved runs and compare two conditions using the same units and explicit time alignment. Verify summaries against known results. Use Polars when supporting many-run analysis by condition, seed, population, and time.
- [ ] **Studio acceptance.** On a packaged build, edit a founder rule, validate, simulate, scrub playback, and export. Repeat with authored tumor and bacterial projects in distinct environments. Exercise invalid input, cancellation, and reopening after restart.

## v0.9.0 — Multicore CPU and release candidate

### Multicore CPU

Keep one-thread execution as the reference and fallback. Add parallel execution inside a single simulation, and validate it before exposing it as a supported run mode. BioDynaMo’s neighbor indexing and thread-local result merging inform this work. [BioDynaMo parallel execution study](https://blog.biodynamo.org/2023/04/PPoPP23-best-artifact-biodynamo.html)

- [ ] **Reference and thread budget.** Profile the sequential release by phase on representative v0.3 and v0.4 fixtures. Record runtime, peak memory, and expected outputs. Resolve a validated thread count in the runtime, use a bounded Rayon pool, and record the requested and effective counts and execution mode. Exercise selection through CLI and Studio.
- [ ] **Parallel field transport.** Split the destination buffer into disjoint slabs, read the same old grid, and preserve per-node arithmetic order. Check exact grid values across thread counts for transport in isolation and check coupled behavior when using the parallel transport phase.
- [ ] **Parallel force evaluation.** Partition candidate pairs from an immutable phase snapshot. Stage pair results and merge them in stable traversal order before displacement. Preserve coincident-pair draw assignment, or version and test any revised stream. Keep birth and removal commits, ID allocation, and contested exchange ordered.
- [ ] **Independent work.** Run independent seeds and conditions on the bounded CPU budget with separate worlds and output directories. Preserve deterministic per-run results and cancellation and failure reporting. Parallelize additional within-run observations only when profiling identifies useful work and their read and draw contracts are explicit.
- [ ] **Parallel acceptance.** Run the same coupled fixture at one thread and at multiple supported worker counts. Require exact IDs, fates, counts, and sample times. Require exact values where arithmetic order is preserved and predeclare tolerances for any other numerical comparison. Verify repeatability at each worker count, cancellation, peak memory, and a measured speedup on a representative single run.

### Release candidate verification

- [ ] **Build and tests.** Run Nextest, formatting, Clippy, Rustdoc, pnpm builds, and Soma and analytic fixtures on release candidates. Check sequential and multicore repeatability, numerical limits, and runtime and peak-memory measurements.
- [ ] **Packages and readback.** Build installable packages for the platforms verified end to end. On a clean installation, exercise offline authoring, execution with more than one CPU worker, vtk.js playback, and ParaView readback. Inspect distribution contents for private paths, credentials, and generated run data.
- [ ] **Release documentation.** Publish install and run instructions, supported thread settings, tested numerical limits, sample projects, licenses, and notices. Record known limits and the procedure for reporting issues.

## v1.0.0 — MVP acceptance

- [ ] **Engine.** Pass the v0.3 sequential engine checks, v0.4 composed biology and environment fixtures, and v0.9 multicore gates on the release build. A user can run one simulation with more than one CPU worker from CLI and Studio and reproduce it using the saved execution settings.
- [ ] **Authoring.** Create or edit a project with one `.soma` model, validate it, run it from CLI and Studio, and recover from a source error. Verify retired YAML inputs are rejected and existing completed runs still open.
- [ ] **Extensibility.** Add a named field and population using supported rules in project data. Reuse a cell model in authored lung and kidney environments with its rules and seed fixed, then verify a predeclared effect of one environmental change. Run a different cell type through the same pipeline.
- [ ] **Scientific results.** Reopen the completed run, compare conditions, inspect it in vtk.js, and open matching VTK outputs in ParaView. Verify shared run identity, times, cell IDs, units, and field values.
- [ ] **Release.** Review installation artifacts, licenses, numerical and performance evidence, and the documented limits before tagging and publishing.
