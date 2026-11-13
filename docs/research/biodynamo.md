# BioDynaMo to SomaSim porting guide

This guide explains the pinned BioDynaMo CPU implementation and the corresponding SomaSim MVP design. Use it with the [engine architecture](../architecture.md#biological-engine-design), [first engine task](../development/first-engine-task.md), and [MVP checklist](../MVP_CHECKLIST.md). Upstream paths refer to commit `1101305846c22f28cbfa5e8f538e76b7a9100f66`. Review the pinned license and notices before adapting upstream code. [Source tree](https://github.com/BioDynaMo/biodynamo/tree/1101305846c22f28cbfa5e8f538e76b7a9100f66) · [LICENSE](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/LICENSE) · [NOTICE](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/NOTICE)

**For contributors.** Start with the relevant subsystem below. Read the upstream function and its tests, identify the state it reads or writes, and record the corresponding Rust invariant. Use the [mathematical agent model](../architecture.md#mathematical-agent-model) to specify observations, actions, and the state transition. Write an isolated test that fails when the invariant is broken. During structural extraction, preserve the current Rust behavior and rerun the baseline. Make numerical changes as separate steps with an equation, units, and a predeclared tolerance. Keep parser, filesystem, UI, and VTK dependencies outside `somasim-core`.

## 1. World ownership and agent identity

**BioDynaMo.** `ResourceManager::GetAgent` uses a UID-to-handle map to locate an agent in storage. `AgentUid` includes an index and a reuse counter. The handle identifies a storage location, and resource-manager mutations maintain the lookup as agents move or are removed. [Agent UID](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/agent/agent_uid.h) · [Resource manager](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/resource_manager.h)

**SomaSim.** `world.rs` owns the agents, field state, and RNG for one run. `agent.rs` owns agent identity and storage lookup. Keep the current monotonically assigned IDs for the MVP. Storage indices are internal and may change during removal. A surviving agent keeps its ID, a daughter receives a new ID, and a removed ID no longer resolves. Add lookup machinery when a rule or observation needs it.

**Check.** Remove an agent between two survivors, then add a daughter. Check survivor IDs and lookups, verify the removed ID is absent, and verify the daughter inherits the parent's population with a fresh ID. Start upstream with `test/unit/core/agent/agent_uid_test.cc` and `test/unit/core/resource_manager_test.cc`.

## 2. Scheduling and visibility

**BioDynaMo.** `Scheduler::Execute` runs pre-, main-, and post-scheduled operations. `RunScheduledOps` runs agent operations before standalone operations. Agent operation traversal can be configured per agent or per operation. The in-place execution context queues additions and removals. Iteration setup and teardown commit those queues to the resource manager. A staged daughter can already be found by UID through the execution context's pending-agent map. Being findable there is distinct from participating in the resource manager's agent traversal. [Scheduler](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/scheduler.cc) · [In-place execution context](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/execution_context/in_place_exec_ctxt.cc)

**SomaSim.** Use one deterministic CPU schedule in `scheduler.rs`. Start by extracting the current order from `Colony::step`. Keep each phase's allowed reads and mutations explicit.

| Phase | Current Rust behavior to preserve during extraction |
| --- | --- |
| Evaluate | Evaluate local interactions from start-of-step positions. Sample the current field for eligible cells before uptake and determine their state. |
| Check and apply | Check capacity before committing agent, field, or RNG changes. Remove interaction victims. Apply uptake and remove oxygen-triggered deaths. |
| Move, grow, and divide | Apply movement and growth to active survivors. Stage daughters and add them after the parent traversal. |
| Resolve contact | Confine cells to the domain and resolve contacts. Newborns participate in contact this step. Their biological rules start the next step. |
| Advance fields | Apply the field solver after cell uptake and mechanical contact. |
| Observe | Sample the completed step at the configured cadence. The runtime also samples the seeded state at step zero and always includes the final step. |

**Check.** Use small models to show when a daughter first acts, when a removal stops affecting subsequent phases, and what a same-step snapshot contains. Verify a capacity failure leaves the previous state intact. Compare repeated runs with the same seed, build, and platform. Start upstream with `test/unit/core/scheduler_test.cc` and `test/unit/core/execution_context/in_place_exec_ctxt_test.cc`. [Current Rust step](../../crates/core/src/lib.rs) · [Runtime sampling](../../crates/runtime/src/simulation.rs)

## 3. Behaviors and division

**BioDynaMo.** Behaviors run on agents. New-agent events can copy a behavior to the new agent or remove it from the existing one according to event masks. `Cell::Divide` creates a division event. Cell initialization splits volume and positions the parent and daughter using the event's ratio and axis. The default overload samples a near-equal ratio. [Behavior](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/behavior/behavior.h) · [Cell division](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/agent/cell.h)

**SomaSim.** Define reusable, typed rules in `behavior.rs` for movement, growth, division, arrest, death, and local interactions. Resolve parameters and references before running. State which rules a daughter inherits and how conflicting outcomes are resolved. Keep the current equal-volume split and seeded direction during extraction. Tumor and bacterial definitions live in project data and reuse these rules.

**Check.** Test pre-division volume conservation, daughter placement and inheritance, arrest and death thresholds, and interactions with multiple eligible neighbors. Start upstream with `test/unit/core/agent/cell_test.cc` and `test/unit/core/behavior/behavior_test.cc`. [Current division contract](../engine/cell-division.md)

## 4. Environment, neighbors, and mechanics

**BioDynaMo.** `UniformGridEnvironment::ForEachNeighbor` searches nearby grid boxes and applies a distance check for the radius-query overload. The mechanics operation uses `InteractionForce` and cell displacement logic. `ForceBetweenSpheres` uses enlarged interaction radii, repulsive and attractive terms, and a special case for almost coincident centers. The search radius and the force law's interaction range must be studied together. [Uniform grid](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/environment/uniform_grid_environment.h) · [Interaction force](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/interaction_force.cc) · [Mechanics operation](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/operation/mechanical_forces_op.h)

**SomaSim.** Use `region.rs` for user-authored domain and region geometry, `spatial.rs` for candidate lookup, and `mechanics.rs` for the selected spherical contact law. Refresh the spatial index when positions change enough to invalidate candidate queries. The current positional relaxation remains the baseline for structural extraction. Port force and displacement together in a later slice and document the interaction range, coefficients, units, boundary handling, and stability limits. Authored lung or kidney regions use the same geometry and query rules.

**Check.** Compare indexed queries with brute force, including mixed radii and domain edges. Test separated, touching, overlapping, and coincident spheres, any selected adhesion range, symmetry, and wall contact. Start upstream with `test/unit/core/environment/uniform_grid_environment_test.cc`, `test/unit/core/interaction_force_test.cc`, and `test/unit/core/operation/mechanical_forces_op_test.cc`.

## 5. Named scalar fields and cell exchange

**BioDynaMo.** The resource manager registers continua and looks them up by name or ID. `DiffusionGrid` implements a scalar field. `ContinuumOp` advances registered continua using elapsed simulation time. Diffusion, grid lookup, and changes to a concentration are separate from the behaviors that request those operations. [Resource manager](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/resource_manager.h) · [Continuum operation](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/operation/continuum_op.h) · [Diffusion grid](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/diffusion/diffusion_grid.cc)

**SomaSim.** The [Rust scalar field module](../../crates/core/src/field.rs) advances the named concentration grids. The YAML compatibility layer resolves the older oxygen configuration to the same field rules. Validate names and resolve them to field IDs before stepping. A field specifies units, grid geometry, initialization, diffusion, decay, sources, and boundary conditions. Cell rules sample or change a field by ID and apply model-specific responses. Oxygen stays a configured field in `.soma`. Keep the current nearest-node sampling and sampling-before-uptake order during extraction. Treat changes to voxel mapping, uptake units, or update timing as numerical changes with their own tests.

**Check.** Test uniform preservation, a single-node impulse, fixed faces, positivity, and stability. Run two fields with different initial values, boundaries, and cell rules. Verify a change to one field affects only its configured consumers. Start upstream with `test/unit/core/diffusion_test.cc` and `test/unit/core/diffusion_init_test.cc`. [Current oxygen contract](../engine/oxygen.md)

## 6. Snapshots, export, and Studio

**BioDynaMo.** Visualization is a scheduled operation. `ParaviewAdaptor::Visualize` reads the simulation step and exports selected agent and diffusion-grid data at the configured interval. [ParaView adaptor](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/visualization/paraview/adaptor.cc)

**SomaSim.** Capture one typed snapshot at the agreed step boundary. The runtime uses that snapshot for the run index, CSV, and VTK exports. Keep data serialization in the runtime and render the selected run and step in vtk.js. The same CLI run must work headlessly. Preserve stable IDs, physical time, units, population and region labels, and field geometry.

**Check.** Verify timestamps and values in the run index and VTK, including step zero, the final step when it falls between intervals, and an empty cell snapshot. When vtk.js is integrated, compare its selected step and data with ParaView. [Rust VTK adapter](../../crates/runtime/src/vtk.rs) · [Verification guide](../verification.md)

## Picking up the next task

Start with sections 1 and 2. Record any change to event visibility, phase order, or random draws before modifying the code. Run the [first engine task's baseline](../development/first-engine-task.md#1-capture-the-baseline) before and after extraction. Use the other sections as the starting point for their respective milestones.
