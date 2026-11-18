# Rust core implementation plan for Soma

**Goal.** Run the biological and spatial mechanisms in the Soma language contract through the shared Rust engine, with repeatable results and a completed-state API for measurements and replay.

**Architecture.** The language resolves declarations, types, units, and references into typed inputs. The core owns agents, local observations, numerical kernels, and deterministic step commits. The runtime owns files, time-series sampling, schema versions, and export.

**Stack.** Rust, the existing `nalgebra` geometry and `ndarray` field grids, and Nextest. Use the bounded Rayon path from the [multicore milestone](../MVP_CHECKLIST.md#multicore-cpu) once the sequential semantics are verified.

**Specification.** Use the [language contract](../../crates/language/README.md), [EBNF](../../crates/language/src/grammar.ebnf), [language execution design](soma-language.md#proposed-agent-rule-execution), and [tissue repair feature case](../../crates/language/examples/tissue-repair.soma). The executable language crate currently exposes a version-header reader that expects `language 1;`. The proposed grammar starts directly with declarations. Task 1 records how to reconcile those entry points before accepting source files. Each numbered task below has an independent acceptance check.

## Current implementation and gaps

| Soma surface | What exists today | Work needed |
| --- | --- | --- |
| `AGENT`, `CELL`, `EXTENDS`, `State`, `Age`, and `POPULATION … OF …` | `World::from_resolved` validates fixed cell rules. `Agents` stores ordered cells and a stable ID lookup. Each cell's population index also selects its rules. | Separate type identity from population membership. Support general agents, typed per-agent state, age, abstract type checking, and resolved inheritance. Tasks 1–2. |
| `Observe`, `When`, `Chance`, `Rate`, `Set`, and `Move` | The scheduler already stages fixed fates and active effects from starting data. The field grid provides concentration and gradient observations. | Add compiled expressions, local bindings, guarded handles, multi-action proposals, deterministic draws, and a transaction that combines fixed and authored effects. Tasks 1–3. |
| `FieldRule`, `FieldHazard`, `Interaction`, `ModulatedBy`, `Chemotaxis`, `Take`, and field `Release` | Fixed uptake, secretion, thresholds, single authored target type, normalized chemotaxis, and point exchange at a grid node. The resolved interaction rule already stores multiple population IDs. | Resolve multiple target types, add modulation and stochastic field fates, debit actual amounts into typed stores, and share withdrawal order across both behavior paths. Tasks 3–4. |
| `Growth`, `DivideAt`, `Division`, `DivisionTransition`, and lifecycle `On` | Equal or configured volume split, seeded or fixed axis, retained parent ID, fresh daughter ID, and delayed first biological action. | Split amount-valued state 50/50, initialize daughter age and type-specific state, resolve daughter type and population, and publish lifecycle events. Task 5. |
| `Inside`, `Contained`, `Capture`, `Create … In Contents`, agent `Release`, `Remove`, and `Rupture` | Stable live IDs and deferred cell additions and removals. The spatial grid indexes world positions. | Store containment edges and distinguish world and container locations. Define observation scopes, release placement, recursive removal, and lifecycle event visibility. Task 6. |
| Named `Field`, `@FixedConcentration`, `@ZeroFlux`, `Region`, `For`, `In`, `Source`, `Delivery`, `Schedule`, `Apply`, `Recruitment`, `SeedPopulation`, and `Disable` | Named scalar grids with diffusion and decay, static field initialization and supply, and box and sphere geometry in the model crate. The runtime configures the core grids using membership predicates. | Share cylinder geometry across seeding and runtime, compile timed sources and spawn events, normalize delivery, and apply condition overrides. Task 7. |
| Physical `SphericalMechanics` | Pair forces, adherence threshold, displacement caps, walls, and positional relaxation. The current force integrator uses volume-based model-mass scaling. | Add an explicit physical mobility or drag model and a versioned integration mode for newtons. Task 8. |
| Regional and containment `Count`, `Where`, and field `Mean` | The core exposes completed cells, IDs, and field grids. The runtime exports sampled counts, fields, timing, and VTK data. | Expose immutable agent types, state, and locations. Evaluate typed selectors, archive effective settings, and prove source-to-result parity. Task 9. |

Inspect the current entry points in [world.rs](../../crates/core/src/state/world.rs), [agent.rs](../../crates/core/src/state/agent.rs), [config.rs](../../crates/core/src/behavior/config.rs), [scheduler.rs](../../crates/core/src/scheduler.rs), [field.rs](../../crates/core/src/environment/field.rs), and [simulation.rs](../../crates/runtime/src/simulation.rs). The existing [world transition contract](world-transition.md) describes the behavior to preserve on the fixed-rule path.

## BioDynaMo reference and compatibility

Use the CPU implementation pinned at `1101305846c22f28cbfa5e8f538e76b7a9100f66`. The repository's audit identifies the source entry points, upstream tests, and existing port differences for that revision. BioDynaMo supplies the reference for agent storage, behavior execution, navigation of the spatial grid, staged lifecycle events, mechanics, and continuum updates. Its published platform paper provides architectural context. [Pinned porting guide](../research/biodynamo.md) · [BioDynaMo platform paper](https://academic.oup.com/bioinformatics/article/38/2/453/6371176)

Use the audit's matched cases for shared mechanisms. Measure pair-force vectors and division geometry with fixed inputs. Compare field updates only after accounting for grid mapping and boundary choices. BioDynaMo's in-place execution, per-thread streams, and pending-agent lookup differ from Soma's start-of-step observations and ordered commit. For authored expressions, atomic groups, containment, scheduling, and physical mobility, define and verify the Soma contract directly. [Cross-engine comparison procedure](../research/biodynamo.md#cross-engine-comparison-procedure)

Across all tasks, preserve existing YAML scientific outputs and the fixed solver's draw order unless an intentional, versioned compatibility change is documented. Apply the repository's [Rust documentation standard](source-documentation.md) and update the transition guide when an observable contract changes. Use checked core construction and stable diagnostic codes. Keep spans and authored names at the model and language boundary. Use ordinary sterile tissue, tracer, and synthetic field fixtures for general engine conformance.

## Ordered implementation tasks

### 1. Establish the resolved interface and a parity baseline

**Touchpoints.** `crates/core/src/state/world.rs`, `world_validation.rs`, and `behavior/config.rs`. Connect `crates/model/src/lib.rs`, `crates/validator/src/lib.rs`, `crates/language/src/lowering.rs`, and `crates/runtime/src/simulation.rs` through a checked resolved model boundary.

- [ ] Capture a release baseline for founder division, the coupled acceptance fixture, and the existing engine fixtures. Include IDs, population slots, times, positions, diameters, and field values.
- [ ] Align the language entry point with the unversioned declaration syntax in the EBNF and examples. Make any support for the existing header an explicit language compatibility decision. Keep the language version strategy at the language and project boundaries. Exercise core changes through resolved fixtures while the production parser is being implemented.
- [ ] Define the resolved inputs for immutable type definitions, population seeding, field slots, state layouts, rule instructions, and condition effects. Reuse typed IDs and add distinct slots for new namespaces where needed. Retain `World::from_resolved` compatibility for current fixed inputs. Feed both formats through the same mechanisms as each task adds support.
- [ ] Resolve parameter dependency order and reject cycles. Check units, integer-only settings, and expression context before seeding. Convert values to the agreed dimensions in µm, min, µM, fmol, and nN. Core validation still checks numerical ranges, dimensions implied by typed inputs, and resolved references. Address the current YAML model's integer-micrometer bounds at lowering so fractional Soma bounds are either preserved in its resolved input or diagnosed explicitly.
- [ ] Verify that `1 um` and `1000 nm` resolve identically, that length-versus-force assignments fail, and that runtime observations in seeding expressions fail before creating a world. Run the founder and coupled parity checks once the parser is available. For coupled parity, compare the same mechanics mode in both formats. The authored nN case has its own gate in Task 8.

### 2. Add agent types and typed live state

**Touchpoints.** `crates/core/src/state/agent.rs`, `colony.rs`, `world.rs`, and `behavior/config.rs`. Type inheritance and override resolution belong in lowering and validation.

- [ ] Keep one ordered identity store. Expose type ID, optional population membership, birth step, and a typed state layout for each live agent. Keep a cell view for existing callers. Resolve `EXTENDS` to immutable defaults and ordered rules before constructing agents. `Abstract` is local to a declaration. Reject cycles, incompatible kinds, and creation of abstract types. Finalize the explicit override spelling in the language before enabling overrides.
- [ ] Give each agent its own values without copying rule definitions per agent. Derive `Age` from the completed index and birth step. Founders start at step zero. Keep scope distinctions between type counts, population membership, and the type used by a newly created agent.
- [ ] Verify that two agents sharing a definition start with independent state, that a concrete child inherits an abstract parent's defaults, and that removing one ID preserves all surviving IDs after compaction. Match BioDynaMo's stable-handle intent while preserving SomaSim's existing monotonic IDs. [Identity reference](../research/biodynamo.md#1-world-ownership-and-agent-identity)

### 3. Evaluate authored rules and commit effects atomically

**Touchpoints.** `crates/core/src/behavior/` for typed expressions and proposals, `scheduler.rs` for resolution, and `state/world_validation.rs` for checked dependencies.

- [ ] Lower the agreed literals, arithmetic, comparison, Boolean operations, `Min`, vectors, type lists, and local bindings into typed instructions. Evaluate `Field`, `Gradient`, `Nearest`, state, age, and timestep on the starting snapshot. Reuse the spatial index and field samplers. Resolve the optional-target type and subtype matching policy for `Nearest` and `Contained` before introducing the selectors. Apply exact neighbor distance checks and break ties by stable ID. Short-circuit Boolean guards and validate access to optional targets.
- [ ] Add typed proposals for `Set`, `Move`, and both forms of `Remove`. Normalize motion directions and treat zero as zero displacement. Compose movement with existing motility before mechanics. Extend the same proposal interface with field transfers and containment actions in Tasks 4 and 6.
- [ ] Add one seeded draw for each eligible `Chance` or `Rate` block, using `1 - exp(-r × dt)` for rates. Resolve groups in stable agent, rule, and source order. Use a temporary overlay for changed slots, grid nodes, and events to validate a group before publishing its changes. Keep ordinary-action grouping and conflicting state-write behavior consistent with the language contract.
- [ ] Stage built-in contact and field fates before authored actions. Preserve final built-in field exchange for field deaths, skip exchange for built-in contact victims, and exclude both from authored actions. Resolve accepted removals before committing pending movement, growth, or division. Project capacity, IDs, and other checked effects from the accepted plan before publishing any world change.
- [ ] Verify a short-circuited guard, stable selection among equal-distance neighbors, and same-seed draws. Verify that an accepted removal cancels a pending birth, a failed group changes no targeted state, and a rejected step preserves completed state, the next ID, and the RNG. [Scheduler reference](../research/biodynamo.md#2-scheduling-and-visibility) · [Spatial reference](../research/biodynamo.md#4-environment-neighbors-and-mechanics)

### 4. Combine authored field exchange and fixed biological responses

**Touchpoints.** `crates/core/src/environment/field.rs`, `behavior/fate.rs`, `behavior/interactions.rs`, and `scheduler.rs`. Reuse the amount conversion and field dependency checks in the validator.

- [ ] Resolve `TargetTypes` against distinct types, validate the singular and plural forms as mutually exclusive, and attempt each eligible neighbor once. Include eligible agents created without a population if their type can be targeted in the same spatial scope. Multiply contact probability by `min(MaxMultiplier, 1 + Gain × concentration)` at the starting concentration and clamp to one. Add `FieldHazard` to field-fate staging with rate `Sensitivity × concentration` and one trial per eligible agent.
- [ ] Use the existing field-node lookup for `Take` and `Release amount Of field`. Resolve exchanges in stable agent order, with each agent's fixed exchanges before its authored groups. Convert using the target grid's node volume, where 1 µM over 1 µm³ is 10⁻⁶ fmol. Debit only the available amount and credit exactly the amount removed if a store is present. Preserve fixed faces and zero normal flux. Specify action acceptance and transfers at a pinned face before enabling them so a store cannot receive an unrecorded debit.
- [ ] Verify that two agents requesting 4 fmol each from a 5 fmol pool receive 4 and 1 fmol in order. Repeat with fixed uptake preceding an authored `Take`, and verify a failed action group returns the debit and store credit. Check fixed faces, equivalent amount balance at two resolutions, zero hazard, and a clamped interaction probability in isolated fixtures. [Continuum reference](../research/biodynamo.md#5-named-scalar-fields-and-cell-exchange)

### 5. Extend division and deliver lifecycle events

**Touchpoints.** `crates/core/src/scheduler/lifecycle.rs`, `scheduler.rs`, and `state/agent.rs`. The validator resolves the daughter type and its unique population.

- [ ] Reuse the existing spherical volume and placement kernels. At accepted division, retain the parent ID and birth step, assign a fresh daughter ID, and split each amount-valued state 50/50 independently of the volume ratio. Copy other compatible inherited state. Define the transition mapping for differing state layouts before allowing them. Start with shared compatible slots and initialize new daughter-only slots from the target definition. Reject transitions that would drop a conserved store until the model has an explicit policy.
- [ ] Make one `DivisionTransition` draw per accepted division. Dispatch the daughter to the resolved type and population, with the parent retaining its type. Queue `On Division` for the retained parent and `On Creation` for the daughter. Founders get their creation event on the first step. Task 6 adds `On Release` using the same queue. Deliver events against the starting snapshot of the next eligible step and drop events for removed recipients.
- [ ] Verify that 10 fmol splits into 5 and 5 with a 2:1 volume split, total volume is conserved, and copied Boolean state and native age follow the contract. Verify a probability-one type transition changes only the daughter, event rules fire once, and events and IDs are unchanged on a rejected step. [Division and behavior reference](../research/biodynamo.md#3-behaviors-and-division)

### 6. Add containment and distinctly scoped queries

**Touchpoints.** `crates/core/src/state/agent.rs` for ownership, `environment/spatial.rs` for world indexing, and the shared scheduler and lifecycle event queue.

- [ ] Represent one location per agent, either a world position or a parent ID. Keep contained agents in the live budget. Exclude them from world mechanics and spatial searches in other locations. Use the outermost world position for field observations and transfers. `Inside()` tests for a container and `Inside(type)` matches the immediate container's type or a descendant. `Contained` selects the lowest matching live ID among direct contents. Keep spatial movement inside a container outside the current geometry. Resolve what `Nearest` means in a compartment without internal coordinates before enabling it there.
- [ ] Validate ownership changes in the staged overlay using live IDs. `Capture` rejects self-containment, competing captures, and cycles. `Create` initializes a contained agent from its resolved definition. Container removal recursively deletes the subtree. `Rupture` moves direct contents outward as one operation, preserving their nested contents. `Release` and `Rupture` attach released agents to the enclosing container when one exists. Contained daughters stay in their parent's compartment.
- [ ] Version the release-placement policy. Proposed first implementation for world release uses seeded candidate centers near the former container, checked against walls and placement constraints in stable ID order. Resolve the candidate budget and insufficient-space behavior before implementation. Reject the entire release group if the selected policy cannot place every required agent. Assign release events only on commit.
- [ ] Verify competing captures, cycle rejection, nested release, recursive deletion, preserved identities, world field routing, and capacity failure on creation. Exercise the mechanism with inert tracers. Use BioDynaMo's ID and deferred-lifecycle design as a reference. The ownership tree and its transitions are Soma-specific. [Identity and lifecycle reference](../research/biodynamo.md#1-world-ownership-and-agent-identity)

### 7. Add cylinder geometry, scheduled supply, and recruitment

**Touchpoints.** `crates/model/src/microenvironment.rs` for region geometry, `crates/validator/src/lib.rs` for resolved masks and schedules, `crates/runtime/src/simulation.rs` for construction, and core field setup, transport, and scheduler for numerical effects.

- [ ] Extend the shared region membership and founder-fit logic with a closed, flat-ended cylinder. Validate the full radial extent against the domain and use radius-aware clearance at the sides and caps for seeded spheres. Reuse this geometry for grid masks, recruitment, and measurement membership. Keep condition seed overrides partial and leave the rest of the population definition intact.
- [ ] Lower start, duration, repeat interval, and run bounds to checked integer step counts. Validate that each half-open window fits in the run, duration fits the repeat interval, and repetitions are positive. Accept at most one delivery for each applied schedule per condition. Require nonnegative regional delivery weights that sum to one. Divide each region's share of the total rate equally over its writable nodes and add overlapping shares. The rate is the sum of node concentration increments per minute. Reject configured regions with no writable nodes. Apply scheduled sources with existing static sources before field transport, after all agent observations.
- [ ] Prepare eligible recruitment events using the resolved population and region. Use a seeded sampler over valid sphere centers and fail validation when the region cannot fit the agent. Commit recruits through the same capacity and ID path as ordinary births, with biological rules eligible on the following step. `Disable` removes only the named recruitment from the resolved condition.
- [ ] Verify cylinder sides, caps, tilted bounds, and founder clearance. Verify that two masks with different node counts deliver the same total amount on the same grid under equal schedules. Test exact start and end steps, repeated windows, overlapping shares, locked boundaries, condition isolation, and rollback when recruitment would exceed capacity. [Spatial and continuum references](../research/biodynamo.md#4-environment-neighbors-and-mechanics)

### 8. Add a physical force integration mode

**Touchpoints.** `crates/core/src/environment/mechanics/forces.rs`, `state/world_validation.rs`, and model, validator, and runtime settings and metadata.

- [ ] Reuse the pinned pair-law geometry and stable pair traversal. Add a distinct physical integration mode with resolved attraction and repulsion in nN/µm, adherence in nN, and a finite positive mobility in µm/(nN·min) or its equivalent drag. Select and document one mobility representation and expose its resolution in the authoring contract. Existing coefficients in model units require a separate calibrated configuration for physical use.
- [ ] Define the overdamped update `displacement = mobility × force × dt`. Preserve direction under the displacement cap and existing wall confinement. Specify the zero-distance force policy in nN, the adherence comparison at equality, and whether mobility is global or varies by agent type. Record the effective profile and solver version with the run.
- [ ] Verify unit equivalence such as `1 pN/nm = 1 nN/um`, mixed radii, attraction and repulsion, an analytic displacement under known force, cap and adherence boundaries, coincident centers, and unchanged legacy force outputs. Compare the pair law against pinned cases independently of the new physical integration. [Mechanics reference](../research/biodynamo.md#4-environment-neighbors-and-mechanics)

### 9. Expose completed measurements and close the Soma acceptance loop

**Touchpoints.** `crates/core/src/state/world.rs` for completed observations, `crates/runtime/src/results.rs` and `simulation.rs` for measurements and output, and language lowering for typed selectors.

- [ ] Expose one immutable completed-state view of stable IDs, types, population membership, location, user state, fields, and step time. Resolve `Count` selectors by type or population before execution and include descendants in type counts. Support environment, region membership by agent center, and direct contents scopes. Evaluate `Where` against the selected agent. Define how experiment and Studio select measurement series. Compute `Mean` over the selected grid nodes, with an explicit missing result for a region containing no samples.
- [ ] Archive effective conditions, units, schedule steps, resolved inputs, seed and execution mode, and versioned result data. Keep files and export policy in the runtime. Verify that cells and contained agents are distinguishable in measurements and replay, with the stored results and VTK view drawn from the same completed state.
- [ ] Parse and lower all examples through the production parser. Run founder and coupled parity fixtures, then run the sterile tissue repair case and compare its conditions. Add isolated controlled tests for each mechanism because a stochastic run may leave some rule branches inactive. The parser, validator, runtime, and engine must all pass before describing an example as executable.
- [ ] Apply the multicore gate after the sequential reference passes. Preserve stable event and RNG assignment, staged commits, and numerical reduction order. Require identical IDs, events, counts, and times across supported worker counts. Test numerical outputs against the declared equivalence policy and benchmark the release builds. [Scientific output and multicore roadmap](../MVP_CHECKLIST.md#v090--multicore-cpu-and-release-candidate)

## Verification and completion

Use the [verification guide](../verification.md) for the full release, frozen-output, and export checks. The core task gate is:

```sh
cargo fmt --all --check
cargo nextest run --locked -p somasim-core -p somasim-validator -p somasim-runtime -p somasim-language
cargo doc --locked -p somasim-core --document-private-items --no-deps
```

At integration, run workspace Nextest, the release CLI baseline, and the headless authoring-to-replay checks. Use pnpm for the desktop build when the run or result interfaces reach Studio. Keep private paths, run output, and benchmark data out of the repository.

Core coverage is complete when each supported grammar mechanism maps to an exercised core operation or a documented model, language, or runtime responsibility. The tissue repair case must parse, validate, run, and reopen with consistent counts, state, event timing, and field values. Pinned comparisons cover shared BioDynaMo mechanisms. The analytic and deterministic tests define acceptance for Soma-specific behavior.
