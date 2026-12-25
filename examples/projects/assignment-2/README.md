# Assignment 2 · NSCLC spatial experiments

Open [the project](assignment-2.somaproj) or select **Assignment 2 · NSCLC spatial experiments** in Studio. The model adapts the Group 5 report's spatial and checkpoint comparisons to the current fixed-step engine. Open [the source](model.soma) to review the illustrative rates, thresholds, and units.

| Layout | What changes from baseline | Conditions |
| --- | --- | --- |
| Baseline | CD8⁺ cells seed throughout the tumor interior. Macrophages and CAFs seed in the tumor and surrounding tissue. | `baseline_untreated`, `baseline_blockade` |
| CD8⁺ exclusion | The same 100 CD8⁺ cells seed in the half opposite the protected side. | `cd8_exclusion_untreated`, `cd8_exclusion_blockade` |
| TAM clustering | The 20 initially protumor-like TAMs seed in a cluster at the protected-side rim. | `tam_clustering_untreated`, `tam_clustering_blockade` |
| CAF clustering | The same 80 CAFs seed in four rim clusters. Initial ECM stays identical. | `caf_clustering_untreated`, `caf_clustering_blockade` |

Each arm starts with 500 cancer cells, 100 CD8⁺ cells, 80 TAMs (40 responsive, 20 initially antitumor-like, 20 initially protumor-like), and 80 CAFs. All arms share the four static nutrient sources, initial biological fields, and seed. For each layout, its two treatment variants have identical founder positions. `SeedPopulation` changes only the specified founder geometry, preserving counts, IDs, and seeded placement draws for unaffected groups.

The shared `CONDITION base` initializes the fields and supplies nutrients at the four vessel regions. `Combine = layout * treatment` pairs each of the four placement choices with both checkpoint settings. The base supplies common values for all eight conditions. A choice marked `Default` keeps those values. [Compact syntax guide](../../../docs/guides/soma-language.md#writing-shorter-models)

The horizon is 168 simulated hours with a five-minute step and a snapshot every six hours. Checkpoint settings are zero or 50% blockade from step zero. The dimensionless `checkpoint_blockade` control enters the modeled CD8⁺ killing rate and is recorded in `resolved.json`. The nine biological fields are held constant across treatment settings at initialization.

## Measurements and assumptions

- The charts report viable cancer burden, cancer count on the protected side, whole-domain and intratumoral CD8⁺ counts, protumor-like TAM count, and field means. Use the ratio of intratumoral to total CD8⁺ counts for infiltration when the denominator is positive. The protected-side count includes arrivals and descendants. The report's founder survival endpoint requires matching the original stable IDs to the export at 168 hours.
- Founder spheres approximate the report's half-sphere and rim-shell sampling. The protected-side and rim readouts use named boxes. The report's 4 × 4 × 4 pocket analysis and paired confidence intervals are downstream analysis of exported runs.
- The nearest target is selected by a fixed center distance. Recognition and checkpoint scores are shared exploratory constants. Accepted lethal hits remove the target directly. The model lacks a separate dying interval, cumulative R01 death counter, vascular recruitment, and CD8⁺ division. Cancer uses growth and size-triggered division with resource-dependent arrest instead of competing division hazards and a free-position gate.
- CD8⁺ exhaustion accrues while a target is in range, whether or not a hit occurs. Exhaustion and fibroblast activation increments are scaled by the timestep.
- The ECM proxy slows chemokine-directed movement; random movement remains. Proton concentration is stored separately from lactate. Convert it to pH on export with `6 - log10(protons in µM)` for positive values. The proxy has no explicit buffering term.

To reproduce a pair, use distinct output directories and the same source seed. The report's 30 matched sets require repeating all eight conditions under 30 independent seeds.

```sh
target/release/somasim run examples/projects/assignment-2/assignment-2.somaproj runs/assignment-baseline --condition baseline_untreated
target/release/somasim run examples/projects/assignment-2/assignment-2.somaproj runs/assignment-blockade --condition baseline_blockade
```
