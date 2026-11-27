# Rust world transition contract

[World](../../crates/core/src/state/world.rs) owns one seeded colony, its scalar fields, and the completed-step index. The colony stores the ordered live cells, the next agent ID, and the seeded RNG. [Behavior configuration](../../crates/core/src/behavior.rs) defines resolved population rules. The [scheduler](../../crates/core/src/scheduler.rs) applies them. The runtime reads cells, fields, and time from one completed world state. See the [mathematical model](../architecture.md#mathematical-agent-model) for the state notation.

## Phase and mutation contract

| Operation in phase order | Reads | Writes and visibility |
| --- | --- | --- |
| Field-slot validation | Resolved field rules and field slots | Read-only. Reject a missing or inactive required field before drawing randomness. |
| Local interaction | Starting cell positions, populations, and interaction rules | Record kill marks by starting cell slot and consume draws on a trial RNG. Every starting attacker can act. |
| Field response | Starting cells, concentrations in µM, and kill marks | Record fates by starting cell slot. All responses use concentrations before any exchange. |
| Active effect staging and capacity projection | Starting volumes, staged fates, and growth and division rules | Sample gradients from the starting grids and stage motion, capped volume, and birth proposals for active survivors. Count the same birth proposals used at commit. Reject an oversized step and discard the trial RNG. |
| Exchange and fate commit | Staged fates, starting centers, and exchange rules | Apply exchange in storage order, update arrest flags, and remove deaths while retaining survivor order. Refresh the live-ID map after compaction. Interaction victims skip exchange. Field deaths exchange before removal. |
| Movement, growth, and division | Active survivors and their staged effects | Update centers and volumes, draw movement and division randomness, and allocate daughter IDs. Append and index daughters after traversal, making them visible to contact this step and to biological observations next step. |
| Confinement and contact | Post-division centers and radii, domain bounds, and the selected mechanics settings | Clamp full spheres. Positional relaxation updates centers within each sweep. The spherical force phase accumulates against a fixed snapshot before committing displacement. Both modes use seeded draws for degenerate pairs. |
| Field advance | Post-exchange concentrations, regional sources, and transport coefficients | Update mutable nodes for the next step’s observations. Fixed faces stay prescribed, and sealed faces evolve with no exterior exchange. |
| Completed step | Successful scheduler return | Publish the new index. The runtime can read cells and fields together and samples step zero, configured intervals, and the final step. |

### Rejection and retry

The world checks for step-index overflow before entering the scheduler. The scheduler checks field dependencies before making any trial draw. The capacity check runs after observations and before the first commit. These three errors preserve the completed index, ordered cells, live-ID lookup, next ID, full concentration grids, and committed RNG. Timing callbacks can report phases completed during a rejected attempt.

Retrying with the same state, rules, and fields repeats the same observations, draws, and rejection. The next trial starts from the last committed RNG, so failed attempts consume no randomness from the run. The capacity regression checks two attempts against the same starting colony and field. The public world regression checks that field dependency rejection leaves the completed index and visible state intact.

The pinned BioDynaMo scheduler provides the reference for staged additions and removals. SomaSim fixes a single phase order, exposes newborns to same-step mechanics after the birth commit, and limits step rejection to checks before mutation. [BioDynaMo scheduling and visibility](../research/biodynamo.md#2-scheduling-and-visibility)

## Authored rule transactions

Authored programs extend the scheduler with immutable type definitions and per-agent state. Fixed-only models keep the original path. All authored guards, expressions, targets, and stochastic blocks observe the starting state. Resolve groups in stable agent, rule, and source order. For each live agent the fixed field exchange is planned before its authored groups. An accepted removal cancels subsequent effects and pending division for the removed agent. A rejected group drops all of its updates. A nonfinite expression or a capacity failure in an action prefix or projected generation rejects the step and preserves the starting RNG, IDs, state, and fields.

`Nearest` lets free agents search for other free agents, including targets exactly at the requested distance. Contained actors receive an absent target. Ties select the lowest stable ID. On large colonies, the first local query can build a shared index over the starting geometry. Later queries reuse its buckets when their radii fit the cached range. Wider queries and small colonies scan the starting generation. Both paths check the same distance and type constraints and consume zero random draws.

A tracked `Take` debits a writable node and credits the amount represented by the grid's actual concentration change. The grid converts concentration to amount with `10⁻⁶ × h³` fmol per µM. Faces held at a fixed concentration reject authored exchange. The scheduler uses sparse node patches so a failed group cannot change a shared lattice. Releases into the world sample at most 64 positions in a shell around the former host and require wall clearance and no overlap. Failed placement rejects the group. Newborns enter the completed state with age zero. Each queued creation, division, or release event is consumed on the following transition; repeated events of the same kind receive separate invocations.

Contained agents keep stable IDs and use the outermost host's position for sensing and exchange. They have no internal coordinates and do not participate in world contact. Saved frame metadata retains their immediate container and state, while VTK geometry contains free agents. Counts and means sample the same completed boundary as the VTK export. The pinned BioDynaMo scheduler and ownership mechanisms inform the stable handles and lifecycle staging. Snapshot-wide authored observations, atomic effect groups, and the containment tree are SomaSim policies. [BioDynaMo porting guide](../research/biodynamo.md)

## Mathematical specification

A live cell has state `(id, population, x, V, arrested)`, where `x` is a center in µm and `V` is volume in µm³. Its radius is `r = (3V / (4π))^(1/3)`. The engine uses `PopulationId` to bind cells and interaction targets to shared rules. This ID is a declaration slot and becomes a numeric index at the export boundary. Agent IDs track individual cells across steps and are never reused within a run. Field slots bind rules to scalar grids by declaration index. Time is `k Δt` minutes at completed step `k`. The engine receives resolved per-step parameters and dimensionless transport coefficients. The validated configuration supplies geometry, rule parameters, and the initial field values.

### Agent observations and actions

| Mechanism | Observation and action |
| --- | --- |
| Seeding | For each configured founder, draw `u` uniformly from the unit ball and set `x = seed_center + seed_radius × u`. Confine the sphere, assign the next ID, and set `V = πd³/6` from the configured diameter `d` in µm. Founders begin active. |
| Local killing | For attacker `i`, eligible targets `j ≠ i` have a configured target population, satisfy `‖xⱼ − xᵢ‖ < R` for radius `R` in µm, and have no prior kill mark in this pass. Mark the target when a uniform draw in `[0, 1)` is below its per-neighbor, per-step probability `p`. A marked attacker can still act during this pass because eligibility uses the starting colony. |
| Field sensing and fate | Each unmarked cell samples the nearest node of each referenced field. Any concentration strictly below its death threshold produces field death. Otherwise, any concentration strictly below its arrest threshold produces arrest. Otherwise the cell is active. Equality satisfies neither below-threshold test. Death takes precedence across fields. |
| Uptake and secretion | For each cell and field rule, apply `c ← max(0, c − uptake) + secretion` to the sampled mutable node. Both terms are concentration increments in µM per step. Cells apply exchange in storage order, so each uptake sees the concentration left by prior exchanges. Arrested cells and cells marked for field death still exchange. Interaction victims skip exchange. |
| Movement and growth | An active survivor with positive movement limit `M` in µm per step draws `u` uniformly from the unit ball and updates `x ← clamp(x + M u, lo, hi)` component by component. Set `V ← min(V + g Δt, V_cap)` for growth rate `g` in µm³/min. The cap is the division volume when configured, or the volume of a sphere with diameter equal to the domain width. Arrested survivors skip these actions. |
| Division | If the updated volume reaches the configured division cap, split the capped volume. By default each resulting cell receives half. With daughter radius `r_child` and random unit direction `n`, place the parent and daughter at `x − r_child n` and `x + r_child n` before confinement and contact. The parent keeps its ID. The daughter gets a fresh ID, inherits the population, and begins active. Explicit division events use the placement equations below. |

### Environment transition

- **Walls and contact.** For each axis clamp the center to `[lo + r_eff, hi − r_eff]`, where `r_eff = min(r, (hi − lo)/2)`. Contact observes the positions after growth and division. With positional relaxation, build a candidate grid each sweep using the largest diameter as bucket width. Visit each pair once in storage and bucket traversal order. If overlap `δ = rᵢ + rⱼ − ‖xⱼ − xᵢ‖` exceeds `min(0.01 × min(rᵢ, rⱼ), 0.01 µm)`, move the centers apart by `δ/2` and confine both again. Separations at or below `10⁻¹² µm` use a seeded unit direction. Later pairs see each correction. Stop at convergence or after 12 sweeps. Crowding and walls can leave residual overlap. See the [spherical force phase](#spherical-force-phase) for the selectable force solver.
- **Grid observation.** Each field uses `n` nodes per axis with spacing `h = (hi − lo)/(n − 1)` µm. For each coordinate use `clamp(round((x − lo)/h), 0, n − 1)`. Midpoints in the domain round toward the higher index. Sensing and exchange share this lookup. Face concentrations can be sensed under both policies. Only sealed faces accept exchange and evolve.
- **Regional supply and transport.** Region membership is tested at each mutable node, with surfaces included. The last initial override wins and regional source rates add. Add each source increment to the post-exchange concentration before transport. Let `c*` denote this updated grid, `α = D Δt/h²` for diffusivity `D` in µm²/min, and `β = λ Δt` for decay rate `λ` in min⁻¹. Update all mutable nodes from the same grid using `c_next(i) = max(0, c*(i) + α Σ[c*(j) − c*(i)] − β c*(i))`, where `j` runs over the six axis neighbors. The explicit solver requires `0 ≤ α < 1/6`, `β ≥ 0`, and `6α + β ≤ 1`. The validator resolves concentration-rate exchange as `rate × Δt` and amount-rate exchange as `rate × Δt / (10⁻⁶ h³)` when the input rate is in fmol/min and the result is in µM. Regional sources add concentration. Fixed faces can supply or absorb it through diffusion, and decay removes it. [Model units](../model.md#named-fields)
- **Commit.** Project the survivor and daughter count before mutating the world. If the step is rejected, retain the completed index, cells, fields, next ID, and RNG state. On success, the completed state includes the new IDs, positions, field values, RNG state, and index `k + 1`. Newborns participate in contact this step. Their first biological observations use the completed state on the next step.

### Seeded randomness

Each world has one `SmallRng` initialized from the experiment seed. Seeding and movement sample cube coordinates and reject points outside the unit ball. Division and contact fallback normalize a nonzero ball sample to obtain a unit direction. The initialization consumes one ball sample per founder, even at zero seed radius. A step consumes eligible interaction draws first, then movement and division draws in survivor order, then any contact fallback draws in sweep order. A successful kill mark suppresses further draws for that target. The spatial index uses fixed offset and insertion order for candidate traversal. Preserve this ordering when reproducing results with the same build and resolved input. A failed capacity check discards the trial interaction draws.

## Resolved inputs and behavior effects

The shared runtime calls `World::from_resolved` with cubic bounds in µm, a seed, the physical step interval in minutes, population declarations, initialized field slots, and optional force settings. The constructor checks cross-references and numerical inputs before seeding. `World::cells`, `World::fields`, and `World::step_index` expose the completed state for external adapters. The lower-level `World::new` and `Colony::step` remain available to callers that supply their own setup.

The population determines the shared rules for every founder and daughter. Resolved field behaviors preserve declaration order and carry typed grid addresses and exchange rates. Active behavior evaluates movement, growth, then division. Growth produces a capped volume and division compares against that volume. The scheduler stages these proposals before the capacity check and commits the same proposals after removals. Movement and division draws occur in survivor order at commit.

Fate precedence is interaction kill, field death, arrest, then active behavior. A field death retains its final exchange. For each surviving or field-dying cell, apply exchange in cell traversal order and then rule declaration order. At each write, uptake consumes up to the current node concentration and secretion adds to the remainder. Later writes can use earlier secretion. Fate observations use the pre-exchange grid for all cells. Daughters inherit their population’s rules and first evaluate behavior on the next step.

For an explicit division event with daughter-to-parent volume ratio `q`, set the parent fraction to `a = 1/(1+q)` and the daughter fraction to `b = q/(1+q)`. Given capped volume `V`, the shares are `aV` and `bV`. Compute the smaller share directly and the larger by subtraction. Let `r` be the radius at volume `V`, `x` the post-movement center, and `n` the unit division axis. The parent center becomes `x − (r/4)b n` and the daughter center becomes `x + (r/4)a n`. Contacts can then separate the overlapping pair. A fixed axis consumes no random draw. An omitted axis uses the existing seeded direction sampler. [BioDynaMo division reference](../research/biodynamo.md#3-behaviors-and-division)

Chemotaxis uses the nearest grid node and estimates each gradient component in µM/µm. Use a centered difference over two grid spacings in the interior and a one-sided difference over one spacing at faces. The cell observes the starting grid, so secretion or a regional source committed during this step can first affect motion on the next step. A flat gradient contributes zero. Otherwise the normalized gradient is scaled by the configured distance in µm per step. Add this vector to the isotropic displacement before clamping the center. Their configured distances sum to an upper bound on active movement. Radius-aware confinement and the selected contact solver follow and can further change the final position. [BioDynaMo chemotaxis implementation](https://biodynamo.github.io/api/chemotaxis_8h_source.html)

## Field sampling and boundary policies

SomaSim uses one clamped nearest-node mapping for sensing and deposition. On each axis it rounds `(x − lo)/h` to the nearest integer, with exact midpoint ties going to the higher node. The pinned BioDynaMo implementation floors the **physical coordinate** before subtracting the lower bound and dividing by the box length, then truncates to an unsigned index for in-domain inputs. Both upstream value reads and concentration changes use that index. For this comparison, both grids have bounds [−2, 3] µm, five nodes per axis, and spacing 1.25 µm. [Pinned source](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/diffusion/diffusion_grid.cc)

| x (µm) | Location | SomaSim node | Pinned BioDynaMo box |
| --- | --- | ---: | ---: |
| −2 | Lower face | 0 | 0 |
| −1.375 | Exact nearest-node midpoint | 1 | 0 |
| −0.75 | Exact nominal grid interval boundary | 1 | 0 |
| −0.01 | Immediately below the integer boundary | 2 | 0 |
| 0 | Exact integer boundary | 2 | 1 |
| 0.5 | Interior node | 2 | 1 |
| 2.875 | Interior point near the upper face | 4 | 3 |
| 3 | Upper face | 4 | 4 |

The MVP keeps nearest-node mapping for both operations. This aligns exchange with the exported node coordinates and avoids changing existing trajectories. The regression test covers the table directly. The new boundary policy affects only models that select it.

- **Fixed concentration** initializes and holds the six faces at the condition’s prescribed concentration. Cells can sense those nodes. Exchange, regional writes, decay, and the Euler stencil update interior nodes only. Diffusion to or from the reservoir can change the total.
- **Zero flux** starts every node at the initial concentration and permits exchange, regional writes, diffusion, and decay at face nodes. Missing stencil neighbors contribute zero by reusing the center value. Every interior link contributes an equal and opposite concentration transfer to its two nodes. Under the engine’s equal represented volume of `h³` per node, including face nodes, the discrete total `10⁻⁶ h³ Σc` fmol is conserved up to rounding with sources, sinks, and decay disabled. This is the solver’s discrete amount convention. The VTK geometry still includes both physical faces. The same conservative stability bound applies to both policies.

## Spherical force phase

Experiments can select the BioDynaMo spherical force law with `spherical_mechanics`. After movement, growth, division, and wall confinement, the engine reads one immutable view of centers and radii. The candidate grid width is the largest inflated diameter. Each unordered pair contributes equal and opposite forces, and the integrator applies all completed net vectors in a separate pass.

Physical contact occurs at the sum of the geometric radii. The interaction cutoff adds twice the resolved margin to that sum. With inflated radii `a = r₁ + margin` and `b = r₂ + margin`, distance `d`, overlap `δ = a + b − d`, and reduced radius `R = ab/(a+b)`, the force on the reference cell is along the neighbor-to-reference axis with signed magnitude `repulsion × δ − attraction × √(Rδ)`. The bundled BioDynaMo preset supplies a 1.5 µm margin, repulsion 2, and attraction 1. Experiment overrides are resolved before stepping and used for both the candidate grid and pair law. Both coefficients are in model force units per µm. Beyond the cutoff the force is zero. Below a separation of 10⁻⁸ µm, the seeded RNG supplies one vector per pair with independent components in [−3, 3) model force units.

A cell moves mechanically only when its net force magnitude exceeds adherence. The uncapped displacement is `Δt F/m`, where mass is volume times a fixed density of one model mass unit per µm³. A model force unit is interpreted as one model mass unit times µm/min for this overdamped displacement rule. These are simulation units and require calibration for physical use. The cap applies to mechanical displacement only. Active motion already ran in the lifecycle phase. Wall handling clamps the full sphere after displacement. This differs from BioDynaMo’s per-cell accumulation and its cap on the combined motion when the mechanical contribution exceeds the limit.

The [isolated mechanics tests](../../crates/core/tests/unit/mechanics.rs) cover pinned force vectors, signed attraction and repulsion, coincident fallback, exhaustive all-pairs comparison, adherence, time and mass scaling, caps, and walls. Existing models keep positional relaxation when the setting is omitted.

With a bounded worker pool, spherical force tasks stage one ordered row of pair results per reference slot in a contiguous batch. Workers read the same centers and radii. The caller merges the rows in original traversal order and draws the fallback vector for each marked coincident pair at its original position in that order. The original positional solver stays ordered because later corrections read earlier positions. Transport workers write disjoint z slabs from the same source-adjusted grid, using the sequential per-node expression. The scheduler joins all slabs before swapping buffers. The random stream, commit order, and published time boundary match the sequential reference. [Parallel verification](parallel-execution.md)

### Snapshot overlap relaxation

`SnapshotContacts = true` selects a separate positional solver. Per sweep, each destination reads the frozen centers and post-lifecycle radii, sums half-overlap corrections in candidate order, and divides by the number of actionable contacts. It then clamps its full sphere to the domain. A coincident pair receives opposite Cartesian directions keyed by its stable IDs, sweep index, and a copy of the seeded stream. This preserves biological draw order. The scheduler rebuilds the grid after all destinations join and stops at a correction-free sweep or at the existing 12-sweep cap. This geometric method can produce a different trajectory from ordered contact while producing the same trajectory at every worker count.

## Stable-ID lookup

Use `World::cell(id)` or `Colony::cell(id)` to read a live agent by its run-local ID. The lookup follows stable compaction at the removal commit and includes newborns after the birth commit. The public world exposes these changes after the step succeeds. Removed and unknown IDs return `None`. Observation and mechanics still traverse the ordered live slice, which preserves draw assignment. The [world transition tests](../../crates/core/tests/world_transition.rs) cover compaction, newborn visibility, and lookup after rejection.

## Validation and diagnostics

External loaders should construct worlds through `World::from_resolved`. Lower-level constructors and regional setup methods require callers to supply validated inputs. The source validator and checked engine construction use the same numerical limits and transport stability predicate. The validator adds authored field paths and the engine identifies resolved slots. [Shared limits](../../crates/core/src/limits.rs)

Checked engine failures carry a typed code and render as `[ERROR] [CODE] message`. For example, invalid initial and fixed-face concentrations have separate identifiers. Recoverable diagnostics use the `[WARN] [CODE] message` convention when a caller can continue. Keep runtime context with the failure and let the caller render it. [Diagnostic codes](../../crates/core/src/diagnostic.rs)

## Source and test layout

Use the [core directory guides](../../crates/core/README.md) to trace a change across neighboring files and find the relevant tests.

`state/` owns data that persists across steps. `environment/` contains the spatial index and numerical operations on the shared domain. `behavior.rs` and `scheduler.rs` stay at the crate root because rules read both groups and the scheduler coordinates their updates. `lib.rs` re-exports the public types, so callers can keep using the same imports.

| Source | Responsibility |
| --- | --- |
| [Agent storage](../../crates/core/src/state/agent.rs) | Keep the ordered live cells and next ID together. Storage slots can shift when agents die. |
| [Colony](../../crates/core/src/state/colony.rs) | Seed the agents and supply storage, RNG, bounds, and fixed rules to the scheduler. The public colony API and world use the same scheduler. |
| [World](../../crates/core/src/state/world.rs) | Own the colony and field grids and publish the completed index. |
| [Rules](../../crates/core/src/behavior.rs) | Expose [population configuration](../../crates/core/src/behavior/config.rs), [resolved rules](../../crates/core/src/behavior/rules.rs), and [active effects](../../crates/core/src/behavior/active.rs). Local interactions and field fates observe the starting snapshot. |
| [World validation](../../crates/core/src/state/world_validation.rs) | Check domains, solver settings, and resolved dependencies before the checked constructor seeds a world. |
| [Lifecycle commit](../../crates/core/src/scheduler/lifecycle.rs) | Apply staged movement, growth, and division in survivor order. Publish daughters before mechanics. |
| [Shared math](../../crates/core/src/math.rs) | Share spherical conversions, displacement vectors, and seeded sampling across mechanisms. |
| [Scheduler](../../crates/core/src/scheduler.rs) | Order observation, validation, and mutation. Accept shared rules and mutable agent storage, fields, and RNG as explicit inputs. |
| [Spatial index](../../crates/core/src/environment/spatial.rs) | Enumerate nearby candidates in stable order. Each caller applies its own eligibility and distance checks. |
| [Mechanics](../../crates/core/src/environment/mechanics.rs) | Share full-sphere wall confinement with seeding and both solvers. [Spherical forces](../../crates/core/src/environment/mechanics/forces.rs) accumulate from fixed geometry. [Positional relaxation](../../crates/core/src/environment/mechanics/relaxation.rs) applies corrections in sweep order. |
| [Field](../../crates/core/src/environment/field.rs) | Own scalar storage and share node lookup across sampling, gradients, and exchange. [Setup](../../crates/core/src/environment/field/setup.rs) initializes grids and regional supply. [Transport](../../crates/core/src/environment/field/transport.rs) applies sources, diffusion, and decay. |

Field buffers use `ndarray::Array3<f64>` in contiguous `(z, y, x)` order. The stencil refers directly to each axis, and export still reads a flat slice with x varying fastest. Agent geometry uses `nalgebra::Vector3<f64>` for distances, movement, division, and contact corrections. Public cell coordinates remain `[x, y, z]` arrays. The kernels preserve the order of random draws and neighbor sums because small changes can affect threshold decisions or seeded replay.

[Colony unit tests](../../crates/core/tests/unit/colony.rs) cover neighbor selection, contact, lifecycle timing, conserved division volume, and seeded movement. [Field unit tests](../../crates/core/tests/unit/field.rs) cover diffusion, exchange, and boundary values. The engine includes these files as test-only child modules so they can inspect private state without expanding the public API.

[World integration tests](../../crates/core/tests/world_transition.rs) use the public API. They check that secretion is visible in the completed field immediately, the growth response first changes on the following step, and a rejected step preserves cells, field values, and the index. The [seeded Soma replay check](baseline.md) checks complete simulation outputs after structural changes.

| Mechanism | Isolated Nextest evidence |
| --- | --- |
| Seeding and movement | `seeding_replays_ordered_ids_and_positions_inside_the_seed_ball` and `movement_is_seeded_and_bounded_per_step` |
| Local observations and killing | `spatial_candidates_cover_brute_force_neighbors`, `interactions_remove_only_targets_strictly_within_range`, and `two_attackers_each_get_a_chance_to_kill_the_same_target` |
| Field lookup, exchange, and fate | `nearest_node_sampling_rounds_midpoints_up_and_clamps_to_faces`, `uptake_decrements_only_the_sampled_interior_node_and_clamps_at_zero`, and `field_thresholds_are_strict_and_death_overrides_arrest_after_exchange` |
| Growth, division, and capacity | `division_conserves_volume_and_stages_one_daughter`, `division_keeps_survivor_ids_after_removal_and_defers_daughter_growth`, `cell_limit_leaves_the_previous_generation_intact`, and `rejected_capacity_discards_staged_interaction_draws` |
| Contact and walls | `contact_splits_overlap_equally_for_a_mixed_radius_pair`, `coincident_pair_separates_symmetrically`, and `dense_contact_limits_overlap_and_keeps_cells_inside` |
| Supply and transport | `regional_overrides_follow_order_and_sources_add_only_at_interior_nodes`, `regional_source_spreads_during_the_same_field_advance`, `diffusion_spreads_an_impulse_to_all_six_axis_neighbors`, `diffusion_moves_a_gradient_and_preserves_fixed_faces`, and `rejects_unstable_diffusion_and_decay_together` |
| Completed transition | `completed_step_exposes_cell_and_field_changes_together` and `rejected_step_keeps_the_world_at_its_last_completed_state` |

When adding a mechanism, document its observations and units at its source, the reason it runs in its phase, and when its effects become visible. Put private numerical checks in `crates/core/tests/unit/` and checks of the public world transition directly under `crates/core/tests/`.

BioDynaMo’s force law and grid-box sampling are separate numerical changes. Use the [porting guide](../research/biodynamo.md) for their reference equations and comparison procedure.

## Engine tooling

Proptest runs through Nextest. The generated layouts vary bucket width, center positions, and cell radii. The test compares exact overlaps found through the index against a brute-force scan. The fixed cases still cover strict-radius interactions and known boundary layouts.

```sh
cargo nextest run --locked -p somasim-core -E 'test(spatial_candidates)'
```

Criterion measures a step from a fresh seeded colony or a fresh concentration grid. The contact cases include neighbor-index construction and overlap correction. The diffusion cases use an empty colony and measure the six-neighbor field update. Both exclude setup and file export. These benchmarks track kernel runtime. Full biological fixtures still supply scaling, peak memory, and time-step sensitivity evidence.

```sh
cargo bench --locked -p somasim-core --bench engine
cargo bench --locked -p somasim-core --bench engine -- --test
```

The second command checks that each benchmark case runs. Criterion writes measurement artifacts under `target/criterion/` during full runs. Proptest and Criterion are development dependencies. See the [MVP checklist](../MVP_CHECKLIST.md) for when to introduce Miette in the CLI, Rayon for parallel runs, and Polars for results analysis.
