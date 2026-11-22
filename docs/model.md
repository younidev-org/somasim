# Author a model

Save one `.soma` document or open it from a portable `.somaproj` archive. Start with the [bundled examples](../examples/projects/README.md), then see the [language guide](development/soma-language.md) for the declarations the runtime accepts. Completed historical runs still open from their saved results.

## Environment

Set `Bounds` to the lower and upper coordinates of the cube in µm. The engine confines each full sphere within the cube after seeding, growth, movement, division, and contact. A sphere as wide as the domain is centered on each axis.

## Named fields

Declare each `Field` under `ENVIRONMENT` with its own `Resolution`, `Diffusion`, and `Decay`. `Resolution` is the number of grid nodes per axis. Use µm²/min for diffusivity and inverse minutes for first-order decay. Each `CONDITION` sets the field's starting concentration through a `For` block. With `@FixedConcentration`, add the boundary concentration in that block. All six faces hold the prescribed value and accept no cell exchange. `@ZeroFlux` allows exchange and regional writes at face nodes while blocking exterior transport.

Under a cell's `FieldRule`, use `Consume` and `Secrete` with a concentration rate in µM/min or an amount rate in fmol/min. For amount rates, the concentration change per step is `rate × Δt / (10⁻⁶ × h³)`, with field spacing `h` in µm. Exchange uses the nearest mutable node and limits uptake to the supply available at commit time. Fields are observed before exchange, so a cell can respond to a change on the next step. Across fields, a death threshold takes precedence over arrest. Arrest pauses active motion and growth and still permits exchange. [Coupled example](../tests/fixtures/language/coupled.soma)

Named fields report their ranges under `field_ranges_um` in viewer JSON and in the counts CSV. Inspect their time series in `vtk/field-<name>.pvd`.

## Microenvironment regions

Define a named region inside `ENVIRONMENT` with `Region name = Box:` or `Region name = Sphere:`. A box uses `Min` and `Max` vectors. A sphere uses `Center` and `Radius`. Membership includes the surface. A population can refer to the region through `Region`. Its seed sphere and initial cell radius must fit inside it. Cells can subsequently leave the seed region.

Use an `In` block inside a condition's field supply for regional `Initial` and `Source` values. Per mutable node, the last initialization wins and source rates add. Sources apply after cell exchange and before diffusion and decay. Cells observe the resulting concentration on the next step. [Lung tissue example](../tests/fixtures/engine/tumor-lung/model.soma)

## Cells

Define reusable `CELL` types and seed them through `POPULATION … OF …` declarations. A population sets `Count`, `Center`, and `Radius`. The seed fixes uniform sampling of centers in the sphere. Cell IDs remain stable over the lifetime of each agent.

Use `Diameter` for starting size, `MovementPerStep` for the maximum isotropic displacement, `Growth` for volume gained per minute, and `DivideAt` for the division diameter. By default the engine splits volume equally and places both cells on a seeded axis. A daughter inherits its parent's type and population and first executes its rules on the next step. The typed engine also implements division ratio and axis overrides and named-field gradient movement. Consult the language guide for what can be authored today and the transition guide for the engine contract. [World transition](development/world-transition.md#resolved-inputs-and-behavior-effects)

An `Interaction` defines a target type, radius, and per-neighbor removal probability. The engine evaluates it from the positions at the start of a step and applies removals simultaneously. [Renal tumor example](../tests/fixtures/engine/renal-tumor/model.soma)

## Experiment

Set `Seed`, `Threads`, `TimeStep`, `Steps`, and `SnapshotInterval`. The current scheduler uses one thread. The runtime always saves step zero and the final step. Conditions share the seeded populations and run settings. The live-cell limit is 250,000. The engine rejects a step that would exceed it before committing any births.

The executable Soma subset uses positional relaxation. The typed engine also supports the [pinned spherical-force preset](../library/mechanics/biodynamo-sphere-v1.toml) with configurable margin, repulsion, attraction, adherence, and displacement cap. That solver stores its effective settings in the run record. [Spherical-force phase](development/world-transition.md#spherical-force-phase)

## Cell division example

[Founder division](../examples/projects/cell-division/model.soma) starts with one 8 µm cell, adds 16 µm³ per minute, and divides at 10 µm. It uses seed 42 and records every two minutes through minute 120. The uniform field has no effect on cell rules.
