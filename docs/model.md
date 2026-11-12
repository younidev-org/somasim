# Author a model

Copy the [tumor spheroid](../models/tumor-spheroid) directory and edit its three YAML files. Every file starts with `schema_version: 1`. The [JSON schemas](../schemas) describe each document's structure. `somasim validate MODEL_DIR` also checks cross-file references, required capabilities, and numerical stability. Unknown YAML keys fail validation with a filename and YAML location.

## Environment

`bounds_um: [min, max]` applies to all three axes of the closed simulation cube. Coordinates and diameters use micrometers. `field` defines one oxygen-like substrate. `resolution` is the grid sample count along each axis. The field uses µm²/min for diffusivity and 1/min for first-order decay.

The pinned BioDynaMo solver holds edge voxels at the condition's boundary concentration. Interior cells consume a fixed concentration increment from the nearest grid sample according to BioDynaMo's voxel lookup. Concentrations clamp at zero. The validator checks the explicit Euler stability condition using the voxel spacing, diffusivity, decay, and time step.

## Cells

`types` holds reusable definitions. A population references a type by ID and supplies a count, center, and radius in micrometers. The seed fixes uniform sampling inside each sphere. IDs contain ASCII letters, digits, underscores, or hyphens.

| Field | Meaning |
| --- | --- |
| `diameter_um` | Initial cell diameter |
| `movement_um` | Maximum isotropic displacement per step |
| `growth_um3_per_min` | Rate of volume gain |
| `divide_at_um` | Diameter at which BioDynaMo divides the cell |
| `oxygen.consume_um_per_min` | Micromolar decrease per minute per cell in its interior voxel |
| `oxygen.arrest_below_um` | Micromolar threshold for pausing movement, growth, and division |
| `oxygen.die_below_um` | Optional lower threshold for death |
| `interaction.target_type` | Type affected by this cell's local interaction |
| `interaction.radius_um` | Neighbor search radius |
| `interaction.kill_probability` | Probability per neighboring source cell and per step |

Suffix `_um` denotes micrometers on geometry keys and micromolar on concentration keys. BioDynaMo applies mechanical displacement to both active and arrested cells. Arrested cells still consume oxygen. The death threshold takes precedence over arrest. Daughter cells inherit their parent's type and population. If growth reaches a division threshold, the engine divides the cell during that step.

## Experiment

Set the random seed, thread count, time step in minutes, number of steps, and snapshot interval in steps. Outputs always include the seeded state at step zero and the final step. Each condition specifies interior and boundary concentration in micromolar. All conditions use the same starting populations and execution settings.

Declare `mechanics` and `diffusion` for every V1 model. Add `movement`, `growth`, `division`, `oxygen_response`, `local_interactions`, and `death` when the model uses those rules. An interaction that removes a cell requires both `local_interactions` and `death`.

## Reference assumptions

The example seeds 1,000 tumor cells within 48 µm of the center and 100 immune cells within 68 µm. Both conditions use a 200 µm cube, an 18³ grid, seed 42, one thread, and thirty one-minute steps. The normal and reduced conditions begin at 40 µM and 8 µM respectively and hold the same concentrations at their boundaries. The tumor arrests below 15 µM and dies below 2 µM. Immune cells use a per-neighbor removal probability of 0.001 within 10 µm. All parameter values are editable in the example.


## Cell division example

[Cell division](../models/cell-division) starts with one 8 µm cell in the center of the world. It grows by 16 µm³ per minute and divides at a diameter of 10 µm. Daughter cells continue the same cycle. The example uses seed 42 and records every two minutes through minute 120. BioDynaMo handles division and mechanical separation. The uniform oxygen field satisfies the V1 schema and has no effect on the cells.
