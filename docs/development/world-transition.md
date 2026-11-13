# Rust world transition contract

[World](../../crates/core/src/world.rs) owns one seeded colony, its scalar fields, and the completed-step index. The colony stores the ordered live cells, the next agent ID, and the seeded RNG. [Behavior configuration](../../crates/core/src/behavior.rs) defines resolved population rules. The [scheduler](../../crates/core/src/scheduler.rs) applies them. The runtime reads cells, fields, and time from one completed world state. See the [mathematical model](../architecture.md#mathematical-agent-model) for the state notation.

| Phase | Observations and parameters | Transition |
| --- | --- | --- |
| Local interaction | Start-of-step positions, population, interaction radius in µm, and per-neighbor probability per step | Draw from the seeded RNG in traversal order. Mark eligible victims strictly within range. All source cells present at the start can participate. |
| Field response | Start-of-step concentration in µM at the nearest grid node for each referenced field | Below-threshold death takes precedence over arrest. Evaluate the responses before applying any exchange. |
| Capacity and lifecycle | Projected live count, including daughters and removals | Reject an oversized step before mutating cells, fields, or the RNG. Interaction victims skip exchange. Other cells apply uptake and secretion in traversal order, including cells that die from the field response. Remove deaths before movement and growth. |
| Movement and growth | Each surviving cell’s state, configured movement in µm per step, and volume gain in µm³ per step | Active cells draw a movement offset if enabled and advance their volume. Arrested cells skip this phase. |
| Division | Updated volume and the population’s division threshold | Split volume equally and use a seeded direction for placement. The retained parent keeps its ID. A daughter inherits the population and gets a fresh ID. Append daughters after parent traversal. |
| Contact and confinement | Post-growth cell geometry and domain bounds | Confine spheres and apply the existing positional overlap solver. Daughters participate now and first run their biological rules on the next step. |
| Field advance | Post-exchange grid, regional sources, diffusivity, decay, and fixed face values | Apply sources, then diffusion and decay. Observations on the next step see these values. |
| Completed step | Updated colony and fields | Increment the world step index after success. The runtime samples step zero, configured intervals, and the final step. A rejected step leaves the last completed index intact. |

## Source and test layout

| Source | Responsibility |
| --- | --- |
| [Agent](../../crates/core/src/agent.rs) and [colony](../../crates/core/src/lib.rs) | Track stable identities, cell geometry, ordered storage, and random draws. |
| [World](../../crates/core/src/world.rs), [rules](../../crates/core/src/behavior.rs), and [scheduler](../../crates/core/src/scheduler.rs) | Bind state and resolved rules to a fixed transition order so the runtime can read a completed step. |
| [Spatial index](../../crates/core/src/spatial.rs) and [mechanics](../../crates/core/src/mechanics.rs) | Separate candidate enumeration from overlap and wall handling so each can be checked independently. |
| [Field](../../crates/core/src/field.rs) | Own scalar storage, point lookup, sources, diffusion, and fixed boundary values. |

[Colony unit tests](../../crates/core/tests/unit/colony.rs) cover neighbor selection, contact, lifecycle timing, conserved division volume, and seeded movement. [Field unit tests](../../crates/core/tests/unit/field.rs) cover diffusion, exchange, and boundary values. The engine includes these files as test-only child modules so they can inspect private state without expanding the public API.

[World integration tests](../../crates/core/tests/world_transition.rs) use the public API. They check that secretion is visible in the completed field immediately, the growth response first changes on the following step, and a rejected step preserves cells, field values, and the index. The [frozen baseline](baseline.md) checks complete simulation outputs after structural changes.

When adding a mechanism, document its observations and units at its source, the reason it runs in its phase, and when its effects become visible. Put private numerical checks in `crates/core/tests/unit/` and checks of the public world transition directly under `crates/core/tests/`.

BioDynaMo’s force law and grid-box sampling are separate numerical changes. Use the [porting guide](../research/biodynamo.md) for their reference equations and comparison procedure.
