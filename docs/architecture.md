# Repository layout

New model inputs enter through standalone Soma texts or portable project archives. Scaffold files document future ownership. Rust crate scaffolds enter the explicit Cargo workspace when they have buildable targets. Studio scaffolds join the application as their views are implemented.

```text
crates/
  language/src/             .soma grammar, tokens, AST, parser, and model lowering
  project/src/              .somaproj archive, single model loading, and templates
  model/src/                Typed cells, microenvironment regions, units, and experiments
  validator/src/            Cross-reference, unit, and numerical validation
  core/src/                 Agent storage, step schedule, biology, mechanics, and fields
  runtime/src/              Run supervision, provenance, snapshots, and VTK export
  cli/src/                  Project and simulation commands
apps/
  desktop/src/              Monaco editor, experiment controls, vtk.js playback, and comparison
  desktop/src-tauri/src/    Native desktop bridge to shared Rust services
library/
  cells/                    Versioned cell templates for insertion into model documents
  fields/                   Templates for biological environmental fields
  mechanics/                Versioned defaults for configurable force coefficients
examples/projects/          Authored .soma project examples
models/                     Historical model inputs for provenance
schemas/                    Historical input schemas
tests/fixtures/             Parser and independent engine fixtures
docs/
  engine/                   Numerical behavior and measurements
  research/                 Source-level engine port notes
  MVP_CHECKLIST.md          Release milestones and acceptance checks
```

`language` lowers a `.soma` document into `model`. The `project` crate will open the single model identified by the manifest inside a `.somaproj` ZIP archive and provide bundled templates for editing that document. The validator resolves rules and checks inputs before the runtime constructs the engine. Both entry points use the runtime to execute runs. The runtime writes results from the core's typed snapshots. Studio uses those results for playback and comparison.

## Biological engine design

### Mathematical agent model

Use Michael Wooldridge's agent–environment model to define the semantics. Each cell has internal state, perceives part of its environment, and applies a behavior rule that selects actions. The environment transition determines how actions and physical processes change the world. In SomaSim, these are biological agents with configurable rules. Wooldridge's perception, state, and action decomposition supplies the formal model. BioDynaMo's CPU architecture supplies the implementation reference. [Wooldridge, *An Introduction to Multiagent Systems*, Chapter 2 teaching materials](https://www.cs.ox.ac.uk/people/michael.wooldridge/pubs/imas/videos/part2/) · [BioDynaMo porting guide](research/biodynamo.md)

```text
Sₖ = (Cₖ, Fₖ, k, Rₖ, next_idₖ)
oᵢ = observeᵢ(S at the rule's scheduled phase)
aᵢ = behaviorᵢ(cell state, oᵢ, configured parameters, random draw)
Sₖ₊₁ = T(Sₖ; validated experiment, Δt)
```

`Cₖ` is the ordered collection of live cells with stable IDs, positions, volumes, and biological state. `Fₖ` is the set of named spatial fields. `k` is the completed step index, `Rₖ` is the RNG state, and `next_idₖ` is the next available agent ID. Cell traversal order is part of the state because it affects random draws and competing uptake. The validated experiment supplies domain geometry, regions, boundary conditions, and behavior parameters. `T` is the ordered composition of observation, action application, lifecycle commits, mechanics, and field updates. A run is the resulting sequence of world states. A snapshot is a read-only view of a selected state for Studio and export. [Implemented transition contract](development/world-transition.md)

For example, an oxygen-response rule samples a named field at the cell's position. If the sampled value falls below its configured arrest threshold, that cell skips movement and growth for the step. For each mechanism, define the observations, action equations, units, and visibility of committed effects. Preserve the existing phase order during structural extraction. For any later change, document how the transition changes and test the result in an isolated fixture. [Implemented equations, draw order, and tests](development/world-transition.md#mathematical-specification)

### Rust modules

Trace the upstream operation and its tests before porting a mechanism. Keep BioDynaMo's division of responsibilities and document deliberate numerical or scheduling differences. The table describes the target structure. [BioDynaMo porting guide](research/biodynamo.md)

| BioDynaMo pattern | SomaSim Rust responsibility |
| --- | --- |
| Simulation and resource manager | `state/world.rs` owns the colony, field slots, and completed index. `state/colony.rs` seeds the run and supplies storage, bounds, rules, and RNG to the scheduler. `state/agent.rs` holds the ordered live cells and next ID. Storage slots can shift without changing the identity seen by rules or outputs. |
| Scheduler and execution contexts | `scheduler.rs` runs ordered phases with explicit read and write rules. Stage births and removals and document when each becomes visible. Keep one deterministic CPU schedule for the MVP. |
| Agent behaviors | `behavior.rs` resolves population rule settings at initialization and evaluates interaction marks and field fates. The scheduler reads those rules when applying lifecycle effects. [Phase and mutation contract](development/world-transition.md#phase-and-mutation-contract) |
| Environment and interaction forces | `model/src/microenvironment.rs` defines shared region geometry for validation and runtime initialization. The core field solver applies the resolved interior-node values. `environment/spatial.rs` supplies neighbor candidates. `environment/mechanics.rs` applies the selected contact law and displacement. Test candidate queries and contact equations independently. |
| Named continua and scalar fields | `environment/field.rs` manages named scalar fields and their grid updates. Resolve field names to IDs before stepping. Oxygen is a model-defined scalar field and cell rules reference it through its ID. Other supported fields use the same machinery. |
| Sampling and visualization adaptors | The core exposes snapshots at defined step boundaries. The runtime writes VTK and run metadata. Studio consumes the outputs through its viewer. |

Use owned Rust state, stable identifiers, and scoped borrows to make mutation boundaries explicit. Keep the initial operation set small and typed. The CPU port targets the behavior, units, and invariants supported by the MVP.

### Extension contracts

- **Resolve configuration before stepping.** Load cell types, behavior parameters, field names, region geometry, initial populations, and experiment settings from `.soma` or its versioned library. Resolve names to typed IDs and validate units, references, ranges, and required parameters. The engine dispatches supported rules by type and accepts new model definitions without species-specific branches or hard-coded field names.
- **Give every consequential value a home.** Keep biological rates, thresholds, and coefficients in the model or library. Give library defaults units, provenance, and documented overrides. Make scientific solver settings explicit in the resolved experiment. Keep mathematical constants and implementation safeguards as named constants or derived limits with a rationale and tests. Record the effective values that affect results in the run metadata.
- **Fields and agents are model data.** Glucose and a diffusible cytokine can use named fields with distinct units, initial conditions, transport coefficients, and source and sink rules. A macrophage can use the existing cell representation with additional typed state and behaviors for sensing, movement, secretion, or contact. New mechanisms that require receptor kinetics, coupled reactions, or engulfment get their own equations and tests. A name alone supplies no biological behavior. [BioFVM multi-substrate transport](https://pmc.ncbi.nlm.nih.gov/articles/PMC4824128/) · [PhysiCell agent–field coupling](https://pmc.ncbi.nlm.nih.gov/articles/PMC5841829/)
- **Communication has an explicit channel and timing.** A rule may sample a field, read a permitted neighbor observation, or emit an effect. The scheduler defines when the effect is applied and when other cells can observe it. Specify aggregation for multiple effects, conflict resolution, and the lifetime of each effect. Any state that changes future decisions, such as activation state or a delayed signal, belongs in the simulation state.
- **Coupling rules have a numerical contract.** State whether a rule supplies an amount per time or a concentration change per time. For amount-based exchange, convert the deposited amount to a concentration change using the receiving volume. Define spatial deposition, uptake limits, and boundary fluxes. Verify the balance of amount for conservative mechanisms after accounting for external sources, sinks, and boundary fluxes. The current oxygen concentration decrement remains a baseline rule during extraction. [BioFVM source and sink formulation](https://pmc.ncbi.nlm.nih.gov/articles/PMC4824128/)
- **Verification applies to each mechanism.** Check stability, nonnegative concentrations, and sensitivity to time step and grid spacing where applicable. Test each rule independently, then test interacting rules with a small model. Biological calibration requires separate evidence for the selected cell type, environment, and parameters.

The MVP exercises these boundaries with two fields and two cell types. One cell type releases a signal and the other senses it and changes state at the documented step. A separate field has its own transport and exchange rules. The fixture uses model-defined names and parameters and checks observed field values and cell state against independently derived expectations.

### Where changes belong

The MVP should prove that the same biological mechanisms can be composed into different models. Keep three kinds of changes distinct in the design and test them at the layer that owns them.

| Change | Owner and contract | Example and acceptance check |
| --- | --- | --- |
| New model using supported mechanisms | The project and library declare cell types, fields, regions, rule parameters, and experimental conditions. Validation resolves references to the same engine inputs for CLI and Studio. | Add a glucose field or a bacterial population using existing rules. Rename the declarations and reuse the population in a second environment. Both changes work through model data. |
| New biological mechanism | The typed model defines its parameters. Validation checks references, units, and supported combinations. The engine defines the state, observation, effect, and phase that gives the mechanism meaning. | Add directional movement in response to a field gradient. Define how the gradient is measured and how the movement combines with other motion. Check the expected direction and displacement in an isolated world before using a tissue example. |
| New numerical method | The engine owns its geometry, indexing, and numerical update. Validation checks that its inputs are valid and the run records which method was used. Export reads the completed state through the runtime. | Add a different grid sampling method. Check boundaries, exact sample values, and cell exchange against analytic cases. Use matched BioDynaMo cases where the two methods share semantics. |
| New observation or output | The runtime derives observations from completed world states. Result schemas carry identity, time, units, and geometry. Studio and VTK adapters consume the same run contract. | Add an observable for activated macrophages after activation state is modeled. Check that summaries, snapshots, and exports agree at a known step. |

### Contract for adding a mechanism

1. **Declare and resolve.** Specify required inputs, units, defaults, valid ranges, and supported combinations. Resolve names and library defaults before stepping. Keep one authoritative source for each capability’s accepted parameters and constraints across the validator and engine.
2. **Observe and act.** Define which agent state, neighbor data, or field values are visible in its phase. State which effects it can produce, their units, how repeated effects combine, which outcomes take precedence, and which state daughters inherit. Specify random draw order when it affects replay.
3. **Commit and publish.** The scheduler owns when mutations take effect. Specify the state that a rejected step retains and the first completed snapshot that exposes the effect. Add output fields when there is a consumer for them.
4. **Verify and record.** Test the smallest world with a known result, then a composition with another rule, then replay through the public pipeline. Record effective parameters and version information needed to interpret the run. A changed numerical default or phase order needs an explicit compatibility decision and an expected result.

Implement typed Rust rules against the documented sequential schedule first. Introduce a shared interface when two concrete mechanisms need it and their tests establish the common contract. External plugins, arbitrary user code, and user-defined phase scheduling remain outside the MVP.

Design the force and transport phases with explicit input snapshots and output buffers. The MVP’s [multicore CPU milestone](MVP_CHECKLIST.md#multicore-cpu) distributes work within a simulation while preserving observation timing and ordered lifecycle commits. The sequential scheduler remains the reference and fallback.

## Studio and scientific output

Studio's frontend is organized around feature ownership under `apps/desktop/src`.

- `studio/` composes the workspaces and owns shared navigation, theme, and action feedback.
- `project/` owns the editable source, saved baseline, validation diagnostics, file actions, and Monaco workspace.
- `experiment/` displays model and condition controls. `simulation/` owns run supervision, placement previews, and the playback timeline.
- `viewer/` renders cell and region geometry. `analysis/` renders the counts chart and sampled results.

`main.tsx` mounts Studio and loads its styles. `studioApi.ts` defines the typed desktop commands used by the feature hooks. Keep file and run state in their respective hooks so the toolbar and workspace views can share the same operations.

Monaco edits the project source and displays diagnostics supplied by the Rust language layer. The project defines populations, named tissue regions, environmental fields, and experiments. A user can reuse a population definition across environments by inserting a template into a different project or selecting a different configured environment. The engine resolves the same typed geometry and field inputs for CLI and Studio runs.

The run index is the common timeline for Studio and scientific exports. vtk.js renders cells, region outlines, and field slices for the selected snapshot. Rust writes full-resolution VTK datasets and time-series indexes for ParaView. The CLI can run and export the project independently of the editor and viewer. Use the [MVP checklist](MVP_CHECKLIST.md) for implementation and acceptance gates.

Studio fits the camera to physical cell radii and uses vtk.js's sphere shader for smooth cells. It retains the displayed frame and matching counts until the requested cells and field are ready. A bounded cache reuses nearby decoded exports and preloads the next sample. The viewport uses an orientation marker and camera presets. The field probe samples the nearest exported grid node, and the cell probe follows the exact saved ID. [SphereMapper](https://kitware.github.io/vtk-js/api/Rendering_Core_SphereMapper.html) · [OrientationMarkerWidget](https://kitware.github.io/vtk-js/api/Interaction_Widgets_OrientationMarkerWidget.html)

vtk.js can support more field analysis from the same ImageData. ImageResliceMapper provides oblique slices, ImageMarchingCubes extracts concentration isosurfaces, and VolumeMapper renders the whole scalar volume. Oblique slices need an explicit interpolation convention. Isosurfaces and volume rendering need performance checks on representative grids before becoming playback defaults. [ImageResliceMapper](https://kitware.github.io/vtk-js/api/Rendering_Core_ImageResliceMapper.html) · [ImageMarchingCubes](https://kitware.github.io/vtk-js/api/Filters_General_ImageMarchingCubes.html) · [VolumeMapper](https://kitware.github.io/vtk-js/api/Rendering_Core_VolumeMapper.html)
