# The .soma language · v0.5 implementation specification

[< Back to SomaSim Studio](../../README.md) • [Documentation Hub](../README.md)

A `.soma` document describes a biological experiment. It defines the cell types, populations, environment, and conditions that the Rust engine will simulate. The author chooses and configures supported mechanisms. The engine owns their equations, observation timing, and effect order. The first milestone ends when a founder division model and a coupled signaling model run through the shared runtime and produce reproducible scientific results. [MVP checklist](../MVP_CHECKLIST.md#v050--versioned-language-and-model-lowering)

## Run the standalone slice

From the repository root, validate and run a headerless model. The output parent must exist, and the run directory must be new.

```sh
mkdir -p runs
cargo run --locked --release -p somasim-cli -- validate crates/language/examples/founder.soma
cargo run --locked --release -p somasim-cli -- run crates/language/examples/founder.soma runs/founder-soma --condition standard
```

The runtime archives the original text in `inputs/model.soma` and records `language_version` in `run.json`. The [coupled fixture](../../tests/fixtures/language/coupled.soma) exercises named fields and fixed cell behaviors. The [measurement fixture](../../tests/fixtures/language/measurements.soma) exercises typed state, rule inheritance, containment, and completed-state observations. Explicit physical force coefficients, timed delivery, and recruitment remain separate milestones.

The CLI renders lexer, parser, and lowering diagnostics with Miette in both `validate` and `run`. Recovered parser errors appear in source order. When a structural error invalidates a statement, the parser skips its indented children and resumes at a sibling or enclosing block. Duplicate assignments and declarations label the conflicting line and the original occurrence. Both locations are half-open UTF-8 byte ranges in the same model file, available to the future Monaco adapter. Lowering begins only after the source passes lexical and structural checks. The lexer and lowering still report one error at a time.

For unstable field transport, the shared validator's `UNSTABLE_TRANSPORT` code maps to the authored `TimeStep` value. Miette displays the value and recovery guidance in both `validate` and `run`. Other numerical checks report shared model property paths until they have a source mapping.

Forward parameter references, type inheritance, and condition inheritance support up to 32 unresolved declarations on the active dependency path. Parameter expressions also share a 128-frame expression nesting budget across references. The compiler reports a diagnostic when either limit is exceeded, including while Studio validates a draft. References to declarations that have already been resolved use the cached definition.

## What authors can express

| Declaration | Required coverage by the end of v0.5 |
| --- | --- |
| `ENVIRONMENT` | Cubic bounds, named scalar fields, box and sphere regions, field resolution, diffusion, decay, fixed concentration and zero flux |
| `CELL` | Initial geometry, movement, growth, division threshold and optional ratio and axis, field uptake and secretion, arrest and death thresholds, local attacks, and chemotaxis |
| `POPULATION` | Reference to a cell type, founder count, seed center and radius, and optional seed region |
| `EXPERIMENT` | Seed, time step, steps, snapshot cadence, optional worker cap, and a choice of snapshot overlap relaxation or spherical mechanics |
| `CONDITION` | Initial concentrations, fixed face concentrations, regional initialization and sources, and founder placement overrides. May extend one other condition. |

Omit `Threads` to use all available CPU workers by default. Set `SnapshotContacts = true` to select independent per-cell overlap updates. This setting is optional and cannot be combined with `SphericalMechanics`. Worker count and contact solver choice are recorded separately. [Parallel execution](parallel-execution.md)

Use the [model guide](../model.md) for the accepted parameters and units. Use the [world transition guide](world-transition.md) for behavior and effect semantics, and the [pinned BioDynaMo comparison](../research/biodynamo.md) for the upstream reference. New cell and field names are model data. A named macrophage can combine supported behaviors now. A mechanism such as engulfment requires its own observation, state, effects, and verification before the language exposes it.

### Shared condition settings

Use a bracketed region list when the same field settings apply to several regions. A single region still uses `In region_name:`.

```soma
CONDITION supplied:
    For oxygen:
        Initial = 40 uM
        In [inlet_north, inlet_south]:
            Source = 0.06 uM/min

CONDITION reduced EXTENDS supplied:
    For oxygen:
        In [inlet_north, inlet_south]:
            Source = 0.03 uM/min
```

Each region name must be declared in `ENVIRONMENT` and may appear once per field in a condition, including across lists and individual blocks. List entries expand in written order. Sources still add where regions overlap, and the last applicable regional `Initial` wins.

A child condition may reference a parent declared later in the file. The compiler rejects unknown parents and cycles. A root condition supplies every field. Children keep omitted fields and properties from their parent, including fixed face concentrations and `SeedPopulation` coordinates. For an inherited regional entry, the child replaces only the written properties, and the entry keeps its original position. New regional entries append in source order. Use `Source = 0 uM/min` to turn off an inherited source. The first authored condition remains the default selection. See the [eight-condition worked example](../../examples/projects/assignment-2/model.soma).

## Source syntax contract

The [language contract](../../crates/language/README.md) and
[EBNF](../../crates/language/src/grammar.ebnf) define the source syntax.
Each project has one `.soma` document containing its model declarations.
The standalone parser begins with declarations, and the runtime records the
language version in run metadata. The earlier header reader remains available
for historical drafts.

## Build order and ownership

1. **Define the grammar and examples.** The language crate defines indentation-based declarations and typed values. Record the language version in project and run metadata. The historical header tests cover the separate reader. Use the founder fixture to verify the expected division timeline and unchanged uniform oxygen.
2. **Implement the lexer and AST.** In `lexer.rs`, scan UTF-8 source with half-open byte ranges into the model document. In `ast.rs`, retain the spans of names, references, values, and units so errors can point to the relevant part of a declaration. Keep the parser independent of the filesystem and engine.
3. **Implement the parser and diagnostics.** In `parser.rs`, use recursive descent for blocks and values. Recover at newlines, dedents, and top-level declarations. Always consume input or stop on error. Return recoverable syntax diagnostics for incomplete editor input and require a clean result for execution. Store severity, stable code, message, primary span, optional related spans in the same document, and a recovery hint in `diagnostics.rs`. Render terminal diagnostics through Miette at the CLI boundary. Convert byte spans to the editor’s line and UTF-16 column coordinates at the Studio boundary.
4. **Lower to the shared model.** In `lowering.rs`, check declaration shape and units, then build `somasim_model::Model` directly. Keep a map from model properties back to source spans, including reference use sites and their declarations. Infer the required engine capabilities from the resolved mechanisms, then share the existing validator for references, geometry, capability combinations, limits, and solver stability. Give semantic diagnostics a structured property path where necessary for span mapping. The validator and engine remain independent of `.soma` syntax.
5. **Connect the runtime and broaden coverage.** Archive the original `.soma` document and language version, load it for execution, and share typed-model validation, live-cell budget checks, and simulation between standalone models and project archives. Keep existing completed runs readable. Use founder division and coupled signaling for parity checks as support grows for regions, mechanics, and additional behaviors.

The interface between layers is **source → tokens → spanned AST → shared Model → validated model → runtime → engine and saved results**. Keep biological rule lowering and editor diagnostics outside `crates/core`. Follow the [source documentation standard](source-documentation.md) for the public and private Rust interfaces.

## Acceptance criteria

- Run founder division and coupled signaling from Soma. Check effective settings, sample times, stable IDs, cell state, population counts, field values, and VTK data. Compare scientific artifacts byte for byte across seeded runs on the same build.
- With two named fields and two populations, rename a declaration and update every reference. Verify that the same rules and trajectories are recovered, with labels and corresponding export names reflecting the rename.
- Verify diagnostics for an unknown language version, duplicate name, unknown reference, incompatible unit, unstable timestep, malformed Unicode-adjacent input, and an unfinished block. Check the primary span and any related declaration span against the same model document.
- Verify that invalid input leaves no simulation output and that an archived valid run reopens through the shared result reader. Run formatting, private-item Rustdoc, workspace Nextest, and the Soma fixture and release replay checks. Use pnpm when the Studio adapter is wired. [Verification commands](../verification.md)

## Extension points

Portable `.somaproj` archives and bundled templates belong to v0.6. Each archive contains a manifest and one model document. Insert template declarations into that document at authoring time so the project contains everything needed to validate and run its model. When type inheritance is added, resolve a hierarchy such as `Cell → ImmuneCell → Macrophage` before engine construction. Specify cycle detection, override precedence, and whether targeting can include descendants. An inherited definition and an equivalent explicit definition should produce the same resolved rules and seeded results. Keep this type-level reuse separate from the division rules that determine what a daughter inherits during a run.

## Proposed lung cancer treatment mechanisms

The [lung cancer treatment example](../../crates/language/examples/lung-cancer-treatment.soma)
describes the Group 5 assignment. Its numbers are illustrative and its proposed
treatment constructs are not implemented. The engine currently supports static
fields, regional sources, seeded populations, contact removal, chemotaxis, and
field responses. Timed schedules, recruitment, treatment responses, and division
transitions below require core and runtime work.

- **Delivery and schedules.** A `Delivery` assigns nonnegative weights to named
  regions whose weights sum to one. Each region's share of `TotalRate` is
  divided equally among its mutable grid nodes. Shares add on overlapping
  nodes, and empty regions or regions without mutable nodes fail validation.
  The rate is the sum of concentration increments per minute across nodes.
  Comparing deliveries for the same field, grid, and schedule therefore matches
  total field amount per step because node volumes are equal. Physical vascular
  flow is outside this approximation.
- **Treatment timing.** A `Schedule` applies at step start times in each
  half-open interval `[Start + k × RepeatEvery, Start + k × RepeatEvery +
  Duration)` for `k` from zero through `Repetitions - 1`. Start, duration,
  repeat interval, and run duration must align with whole steps. Repetitions are
  positive, duration is positive and no greater than the interval, and every
  interval must fit in the run. Each condition selects one delivery per applied
  schedule. Sources commit with field supply after observations and become
  visible to cells on the next step.
- **Field-dependent death.** `Sensitivity` is a nonnegative hazard coefficient in
  µM⁻¹ min⁻¹. A live cell observing concentration `c` for step `dt` has
  death probability `1 - exp(-Sensitivity × c × dt)`. Draw once per eligible
  agent in stable traversal order using the trial stream. Stage field-induced death with
  other fates before capacity checks. A killed cell cannot divide that step.
- **Interaction modulation.** `Gain` is nonnegative in µM⁻¹ and
  `MaxMultiplier` is at least one. `ModulatedBy` belongs to an interaction.
  At the starting field concentration `c`,
  multiply an interaction's baseline probability by
  `min(MaxMultiplier, 1 + Gain × c)` and clamp the result to one. Apply the
  same per-target attempt ordering as ordinary contact removal.
- **Multiple targets.** `TargetTypes` resolves each named cell type to its
  population slots. Duplicate names fail validation. Each eligible neighbor is
  attempted once using the existing interaction ordering.
- **Resistance transition.** At division, `DivisionTransition` independently
  draws once with `Probability`. On success, only the daughter receives the
  `DaughterType` rule set and population identity. The target type must have
  exactly one population to make the identity unambiguous. The parent retains
  its identity and type. Resistance is inherited by descendants because they
  use the resistant population's rules. This represents a fixed per-division
  mutation probability and does not infer resistance from drug exposure.
- **Recruitment and placement.** `Recruitment` seeds `Count` cells in the
  named region at step start times in `[Start, End)` separated by
  `Interval`. Times align with whole steps, interval and count are positive,
  and the region must accommodate the full seeded sphere. New agents receive
  stable IDs in deterministic schedule order and first act on the following
  step. The sampler must be specified and validated for each supported region.
  `SeedPopulation` overrides a population's initial center and radius only
  for that condition. Existing region and domain constraints still apply.
- **Failure and output.** Validate all references, units, timing, projected
  capacity, and region support before commit. A rejected step preserves the
  preceding cells, fields, IDs, schedule state, and random stream. Record
  effective schedules, delivery weights, cell type and population identities,
  treatment field values, and sampled snapshots. Compare drug exposure and
  survival across spatial regions and track sensitive and resistant counts.

Implementation should follow the pinned BioDynaMo CPU reference for agent
ownership, behavior scheduling, spatial queries, and field transport. The
treatment-specific probability laws above are SomaSim model choices and need
isolated analytic and seeded tests, followed by coupled comparisons against
matched controls. A calibrated biological interpretation also requires
literature-supported parameters and sensitivity analysis.

The lung sketch uses cylindrical vessel supply regions and counts immune cells
within a named tumor core. Cylinder support requires spatial membership and
founder containment checks before the region can supply a field or seed a
population. The cylinder represents a static source footprint. Blood flow
requires a separate transport mechanism. Regional counts use agent centers
from the completed snapshot.

## Authored agent rule execution

The [general biology sketch](../../crates/language/examples/general-biology-design.soma)
expresses an agent's local observations, decisions, and actions. For this proposed
rule system, agents observe a shared start-of-step world snapshot. Rules are
evaluated in declaration order, and each rule observes the agent's starting
state. An accepted state update becomes observable on the next step. A
condition that references a missing observation evaluates to false. The
compiler must reject access to an absent target outside a guard.

Lifecycle rules consume committed events on the next step. The retained parent
receives a division event, a new agent receives a creation event, and a released
agent receives a release event. Movement rules read the starting field
gradient and stage normalized displacements for the active movement phase.

Observations identify agents by stable ID. A nearest-neighbor query breaks
equal-distance ties by the lowest live ID. Each eligible `Chance probability:`
or `Rate r:` block proposes an independent atomic action group and consumes
one seeded draw. A rate uses `1 - exp(-r × TimeStep)`. Blocks run in rule
declaration order against the starting snapshot. A stochastic block can appear
under `When`, and its body may contain actions and guards. Actions outside
stochastic blocks form one atomic group per rule. Resolve proposals in stable
agent and rule order, then by group source position. The first enabled action
sets the source position of the ordinary group. Reject an entire group when a
required action cannot be accepted. Reject conflicting state writes unless the model defines
precedence or aggregation.

Plan built-in and authored effects from the same starting snapshot. Stage
built-in contact and field fates first. Contact victims skip exchange. Cells
with a built-in field death retain their final built-in exchange, and neither
kind of victim submits authored actions. For each remaining agent in stable
order, resolve its built-in field exchanges in declaration order before its
authored action groups. A withdrawal uses the amount left at that grid node.
A tracked `Take` credits the same amount it withdraws. A rejected action
group changes neither the available balance nor the receiving store.

An accepted removal invalidates later proposals that require the removed
agent. Apply movement, growth, and division only for survivors eligible for
those effects, with removal taking priority over pending division. Capacity
projection uses those same accepted outcomes before publishing the step.
Mechanics and transport follow the lifecycle phase. This order specifies the
planned rule integration and builds on the
[current fixed-behavior contract](world-transition.md#phase-and-mutation-contract).

One target can have only one container, and an agent cannot contain itself or
create a containment cycle. A contained agent retains its identity and can run
rules, grow, and divide. Daughters share its container. Field observations use
the outermost container's environmental position. Internal movement requires
an internal geometry model. `Remove` deletes the acting agent and all contained
agents recursively. `Rupture` atomically removes the acting agent and releases
its direct contents into its surroundings, preserving their own contents. A
seeded placement policy and handling of insufficient surrounding space still
need an engine contract.

Births and removals are staged. Daughters inherit their parent's configured
rules and run biological rules on the following step. The parent keeps its ID
and age. The daughter receives a fresh ID and age zero. Amount-valued state is
split equally between parent and daughter independently of the volume ratio.
Boolean, dimensionless, and other state values are copied. Amount state is
nonnegative and represents an intracellular store; reference quantities belong
in parameters. This SomaSim state policy requires implementation and tests. This follows the current
SomaSim phase contract and uses BioDynaMo's scheduler and staged agent lifecycle
as references. BioDynaMo also supports in-place behavior execution and different
traversal orders, so a universal start-of-step snapshot and the containment
conflict policy are explicit SomaSim design choices, not claims of identical
upstream execution. See the [pinned scheduler reference](../research/biodynamo.md#2-scheduling-and-visibility).

The observation-to-action mapping and environment transition fit the formal
agent model described in [Wooldridge's agent and environment lectures](https://www.cs.ox.ac.uk/people/michael.wooldridge/pubs/imas/distrib/pdf-slides/lect02.pdf).
That model permits history-dependent and nondeterministic environments, and
does not prescribe the snapshot or conflict policy above. Agent memory must be
represented explicitly in state when a rule depends on past observations.

In rule syntax, `Release amount Of field` stages an amount added
to the local field node. This represents production or secretion, with the
model responsible for its source. `Release target` stages release of an
identified contained agent. The type and units of the arguments determine which
form applies.

## Measurements

```soma
MEASUREMENTS:
    Count receivers In tissue
    Mean cue In tissue
```

`Count` accepts a named founder population or a type including its descendants. `In Environment` selects free agents, and a named region tests the center of each free agent against its inclusive surface. `In Contents(host)` selects the direct contents of all live containers of the named type or its descendants. In each scope, optional `Where` applies a typed Boolean expression to each selected agent's completed state. Use `target exists` to guard optional handles in rules; in measurements, a comparison involving an absent handle evaluates to false.

`Mean` averages field concentrations at lattice nodes in the named region with equal weights, including nodes on the region surface. An empty mask produces a missing value. Saved samples appear at the same steps and times as the cell and field exports. Studio reads the saved series in declaration order, including when reopening a run. [Executable example](../../tests/fixtures/language/measurements.soma)
