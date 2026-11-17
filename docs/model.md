# Author a model

Copy the [tumor spheroid](../models/tumor-spheroid) directory and edit its three YAML files. Every file starts with `schema_version: 1`. The [JSON schemas](../schemas) describe each document's structure. `somasim validate MODEL_DIR` also checks cross-file references, required capabilities, and numerical stability. Unknown YAML keys fail validation with a filename and YAML location.

## Environment

`bounds_um: [min, max]` applies to all three axes of the closed simulation cube. Coordinates and diameters use micrometers. `field` defines one oxygen-like substrate. `resolution` is the grid sample count along each axis. The field uses µm²/min for diffusivity and 1/min for first-order decay.

The Rust solver holds all six faces at the condition's boundary concentration. It samples the nearest grid node for each cell and deducts uptake from interior nodes, with a floor of zero. The validator checks the explicit Euler stability condition using the node spacing, diffusivity, decay, and time step.

## Named fields

Use `environment.yaml.fields` for a list of named concentration grids. Each field has its own resolution, diffusion rate, and decay rate. Each experiment condition supplies `initial_um` for every declared field by name. A field may declare `boundary_policy: fixed_concentration` (the default) or `boundary_policy: zero_flux`. Fixed concentration requires `boundary_um` in each condition. Zero flux omits it, initializes all nodes with `initial_um`, and permits exchange and regional writes on face nodes while blocking transport across the exterior. Legacy single-field oxygen uses fixed concentration. These concentrations are in µM. A cell type may declare `field_rules` that refer to those names. Declare `field_response` in the experiment when using these rules, and `death` when a death threshold is present. See the [two-field signaling fixture](../tests/fixtures/engine/signaling).

A rule can use `consume_um_per_min` and `secrete_um_per_min` for concentration changes per cell, or `consume_fmol_per_min` and `secrete_fmol_per_min` for amounts per cell. Choose one unit for uptake and one for secretion. The validator converts each rate to a concentration change per step before execution.

For an amount rate, the conversion is `Δc [µM] = rate [fmol/min] × Δt [min] / (10⁻⁶ × h³ [µm³])`, where `h` is the spacing of the target field. Each cell exchanges with its nearest grid node. At a mutable node, uptake is limited to the amount available when that cell is processed, then secretion is added. Cells are processed in simulation order, so competing uptake can depend on that order. Fixed boundary nodes accept neither uptake nor secretion.

Rules read fields at the start of the step. A receiver can respond to a new signal on the next step. Below-threshold death takes priority over arrest across all referenced fields. An arrest threshold pauses growth and movement while allowing exchange. The amount balance applies to the extracellular exchange itself. Diffusion, decay, regional supply, and fixed boundaries can change the field total.

Named runs report each range in `field_ranges_um` and in the counts CSV. Open `vtk/field-<name>.pvd` in ParaView to inspect a field's time series. Existing single-oxygen YAML continues to use its original inputs and output names.

## Microenvironment regions

The domain is a cube with the same inclusive bounds on each axis. For populations without a region, validation requires the seed sphere of possible centers to fit in the cube. The engine then clamps founder centers inward by the cell radius so the whole cell fits. Movement, growth, division, and contact end with the same full-sphere wall constraint. A sphere as wide as the domain is centered on each axis.

Declare named `regions` in `environment.yaml`. A box uses `shape: box` with `min_um` and `max_um` vectors. A sphere uses `shape: sphere` with `center_um` and `radius_um`. Regions must fit inside the simulation domain. Membership includes their surfaces.

A population can name a `region` in `cells.yaml`. Its existing seed sphere, plus the initial cell radius, must fit entirely inside that region. The engine samples the same seed sphere as before. Cells can leave the region during the run. World boundaries still govern confinement.

For a named field, a condition may list `regions` under its field supply. Each entry names a region and sets an optional `initial_um` concentration or `source_um_per_min` rate. At overlapping mutable grid nodes, the last specified initial value wins and source rates add. Fixed boundary nodes keep their configured values. A region containing no mutable grid nodes has no field effect.

Source rates add concentration in µM per minute at each matching mutable node. They apply after cell exchange and before diffusion and decay. Cells observe the resulting field on the next step. The [regional supply fixture](../tests/fixtures/engine/regional-fields) uses the same cells and seed in two conditions. The supplied cell resumes activity on step two, while the unsupplied cell remains arrested.

## Cells

`types` holds reusable definitions. A population references a type by ID and supplies a count, center, and radius in micrometers. The seed fixes uniform sampling inside each sphere. IDs contain ASCII letters, digits, underscores, or hyphens.

| Field | Meaning |
| --- | --- |
| `diameter_um` | Initial cell diameter |
| `movement_um` | Maximum isotropic displacement per step |
| `growth_um3_per_min` | Rate of volume gain |
| `divide_at_um` | Diameter at which the cell divides |
| `division` | Optional ratio and axis for BioDynaMo-style placement |
| `chemotaxis` | Optional named field and directed movement distance per step |
| `oxygen.consume_um_per_min` | Micromolar decrease per minute per cell in its interior voxel |
| `oxygen.arrest_below_um` | Micromolar threshold for pausing movement, growth, and division |
| `oxygen.die_below_um` | Optional lower threshold for death |
| `interaction.target_type` | Type affected by this cell's local interaction |
| `interaction.radius_um` | Neighbor search radius |
| `interaction.kill_probability` | Probability per neighboring source cell and per step |

Suffix `_um` denotes micrometers on geometry keys and micromolar on concentration keys. The contact solver displaces both active and arrested cells to reduce overlap. Arrested cells still consume oxygen. The death threshold takes precedence over arrest. Daughter cells inherit their parent's type and population. If growth reaches a division threshold, the engine divides the cell during that step.

The Rust engine evaluates local interactions from the start-of-step positions. A source cell can remove a neighbor of its configured target type within the interaction radius. Removals are simultaneous. Remaining cells sample oxygen before any uptake, then apply arrest or death. Arrested cells and cells dying from oxygen shortage contribute uptake for the current step. Growing cells can move and divide. Contacts resolve next using a spatial grid rebuilt at the start of each of up to 12 sweeps. Crowded colonies can retain overlap. The field diffuses after uptake. Daughter cells first run their biological rules on the next step.

These optional keys belong inside a cell type in `cells.yaml`:

```yaml
divide_at_um: 10
division:
  daughter_to_parent_ratio: 2
  axis: [1, 0, 0]
chemotaxis:
  field: oxygen
  movement_um: 0.5
```

Omit `division` for the existing seeded equal split and tangent placement. With an explicit event, the daughter-to-parent volume ratio must be between 10⁻⁶ and 10⁶ inclusive. The optional axis is a finite nonzero vector in world coordinates pointing toward the new daughter. The runtime normalizes it. Omitting the axis samples a seeded isotropic direction. Explicit events use the BioDynaMo offset equations before wall and contact correction.

Chemotaxis requires the `movement` capability and a declared scalar field. Its distance is in µm per step and ranges from zero to the domain width. The sum of the random and directed distances bounds active movement before walls and contact. [Transition equations](development/world-transition.md#resolved-inputs-and-behavior-effects)

## Experiment
A condition can set `kill_probability_overrides` as a map from attacking cell type IDs to probabilities in [0, 1]. Every named type must define a local interaction. Types omitted from the map use the probability in `cells.yaml`. The [Assignment 2 model](../models/assignment-2/README.md) uses this to disable killing while retaining the immune population.

Set a positive random seed, `threads: 1`, the time step in minutes, the number of steps, and the snapshot interval in steps. Outputs always include the seeded state at step zero and the final step. Each condition specifies interior and boundary concentration in micromolar. All conditions use the same starting populations and execution settings. The engine allows up to 250,000 live cells. Validation rejects larger starting populations, and a run fails before any division that would exceed the limit.

Add the following optional settings to `experiment.yaml` to use spherical force mechanics. Omit the block to use positional relaxation.

```yaml
spherical_mechanics:
  preset: biodynamo-sphere-v1
  interaction_margin_um: 1.5
  repulsion: 2.0
  attraction: 1.0
  adherence: 0
  max_displacement_um: 0.25
```

The preset and each of the three force coefficients are optional. Omission selects the bundled [BioDynaMo preset](../library/mechanics/biodynamo-sphere-v1.yaml) and its defaults. The interaction margin extends each radius in µm and accepts values from 0 to 1,000,000. Repulsion and attraction accept values from 0 to 10¹² model force units per µm. Zero disables the corresponding force term for noncoincident pairs. The solver version owns the coincident-center fallback and tolerance. Each run records its preset, effective coefficients, and numerical policy in `run.json`.

Adherence is a finite nonnegative net-force threshold. The cap is a finite positive mechanical displacement in µm per step. Active movement is configured separately and the engine still confines the full sphere to the domain. The values above illustrate the syntax. See the [spherical force phase](development/world-transition.md#spherical-force-phase) for the law, units, and numerical differences.


Declare `mechanics` and `diffusion` for every YAML model. Add `movement`, `growth`, `division`, `oxygen_response`, `local_interactions`, and `death` when the model uses those rules. An interaction that removes a cell requires both `local_interactions` and `death`.

## Reference assumptions

The example seeds 1,000 tumor cells within 48 µm of the center and 100 immune cells within 68 µm. Both conditions use a 200 µm cube, an 18³ grid, seed 42, one thread, and thirty one-minute steps. The normal and reduced conditions begin at 40 µM and 8 µM respectively and hold the same concentrations at their boundaries. The tumor arrests below 15 µM and dies below 2 µM. Immune cells use a per-neighbor removal probability of 0.001 within 10 µm. All parameter values are editable in the example.


## Cell division example

[Cell division](../models/cell-division) starts with one 8 µm cell in the center of the world. It grows by 16 µm³ per minute and divides at a diameter of 10 µm. Daughter cells continue the same cycle. The example uses seed 42 and records every two minutes through minute 120. The Rust engine handles division and mechanical separation. The uniform oxygen field satisfies the YAML schema and has no effect on the cells.
