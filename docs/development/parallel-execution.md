# Multicore execution

[< Back to SomaSim Studio](../../README.md) • [Documentation Hub](../README.md)

Studio defaults to **CPU workers → All available**. On the CLI, omission of `EXPERIMENT → Threads` uses every logical CPU available to the process. Pass `--threads all` to override a model's explicit cap. Numeric requests from 1 through 64 are limited to the CPU count available to the process. A single effective worker executes the selected solver inline. More workers create a private Rayon pool for the eligible phases.

`run.json` records the requested and effective counts, the automatic selection flag, and the execution mode. The `threads` compatibility field holds the effective count. `resolved.json` and `timing.json` record the settings alongside their existing scientific and performance metadata. Historical records can omit the execution block.

```sh
cargo build --locked --release -p somasim-cli
target/release/somasim run examples/projects/bacteria-kidney/bacteria-kidney.somaproj kidney-run \
  --condition supplied --threads 2
target/release/somasim batch examples/projects/bacteria-kidney/bacteria-kidney.somaproj kidney-batch \
  --seed 42 --seed 43 --threads 4
```

A batch runs the product of the selected conditions and seeds. Omit `--condition` to use all authored conditions or repeat it to select a subset. Each job runs sequentially in the shared pool budget and owns its world, RNG, and output directory. The original model text remains archived. The record and resolved inputs include the effective seed. `batch.json` records each terminal outcome in condition and seed order. Ctrl+C requests cancellation for all jobs, including jobs still queued. One job can fail without suppressing the other outcomes.

## Ordered numerical work

The bundled Studio models use `SnapshotContacts = true`. This selects `snapshot-relaxation-v1` with either one worker or many. Every sweep reads frozen centers, and each cell accumulates its own corrections in stable neighbor order. Workers write disjoint cells, so there is no central force merge for this solver. It averages half-overlap corrections, clamps full spheres to the walls, and uses a pair-specific seeded direction for coincident centers without consuming biology's random draws. The existing overlap tolerance and 12-sweep cap still apply. Dense contacts can retain residual overlap at the cap.

Add `SnapshotContacts = true` under `EXPERIMENT` to use this solver in an existing model. It changes the contact trajectory relative to ordered relaxation, so the solver is recorded independently of the worker count. The setting is incompatible with a simultaneous `SphericalMechanics` block. [World transition](world-transition.md#spherical-force-phase)

Transport joins disjoint destination z slabs before the grid swap. Explicit diffusion and decay read the same source-adjusted old grid and use the same per-node arithmetic in both modes. Grids below 17 nodes per axis use the inline path.

An opt-in `SphericalMechanics` experiment block selects the pinned model-unit force law. Set `MaxDisplacement` in length units and optionally override `InteractionMargin`. The bundled coefficients and zero adherence use the existing numerical model. Physical force overrides remain reserved for a calibrated mobility contract. Existing models without this block retain ordered positional relaxation.

At 128 or more cells, the spherical force kernel evaluates candidate pairs in bounded batches from immutable centers and radii. Rows merge in reference traversal order, coincident draws come from the same run-local stream in that order, and displacement follows the complete merge. Biology, ID allocation, contested exchanges, and the original ordered positional solver remain sequential inside one world. This uses BioDynaMo’s phase separation and candidate lookup as a reference while keeping SomaSim’s single draw stream instead of assigning per-thread streams. [Pinned BioDynaMo notes](../research/biodynamo.md) · [World transition](world-transition.md#spherical-force-phase)

## Release reference

The sequential reference was captured with the v0.8.0 release before enabling Rayon. The host was Linux x86-64 on an Intel Core i3-1115G4 with two physical cores and four logical CPUs. Both fixtures used seed 42. Phase times and total are from `timing.json`. GNU `time` supplied peak RSS.

| Phase | Dense tumor spheroid, normal (ms) | Regional lung tumor, supplied (ms) |
| --- | ---: | ---: |
| Setup | 0.529 | 0.520 |
| Validation | 0.006 | 0.001 |
| Local interactions | 85.551 | 0.002 |
| Field sensing | 5.211 | 0.016 |
| Capacity check | 2.570 | 0.008 |
| Exchange and removal | 7.604 | 0.017 |
| Movement, growth, and division | 9.573 | 0.011 |
| Mechanics | 2528.362 | 5.831 |
| Field transport | 0.526 | 0.435 |
| Snapshot and export | 51.077 | 1.331 |
| Total | 2691.757 | 8.247 |
| Peak RSS (KiB) | 25,740 | 5,860 |
| Expected final result | 31,960 cells at 30 min (31,860 tumor and 100 immune) | 48 cells at 12 min |

These fixtures exercise the v0.3 dense contact and v0.4 coupled regional-field cases. Their mechanics times reflect positional relaxation, which remains ordered. Both fixtures' v0.9 one-worker viewer and VTK outputs matched the v0.8 reference byte for byte.

## Multicore acceptance

```sh
cargo nextest run --locked --release --workspace
python3 tests/parallel-acceptance.py target/release/somasim
# With tauri-driver on a Linux desktop
python3 tests/studio-smoke.py target/release/somasim-studio --parallel
```

The kernel tests compare field and force bits at 2 and 4 workers and check the next RNG draw after coincident pairs. The coupled test compares bytes in entire viewer and VTK result directories at 1, 2, and 4 workers, including repeat runs. The expected equivalence is exact: IDs, fates, counts, positions, field values, and sample times. No numerical tolerances are applied. Runtime tests cover a cancelled multicore run and batch cancellation and mixed success/failure.

The release benchmark raises the regional lung fixture’s grid to 129 nodes per axis, reduces diffusivity for stability, and uses 160 steps with snapshots at steps 0 and 160. It retains oxygen sensing, uptake, and slow growth with no division. All nine runs produced the same files and 24 final cells at 160 minutes.

| Requested / effective workers | Median total (s) | Median transport (s) | Max peak RSS (KiB) |
| --- | ---: | ---: | ---: |
| 1 / 1 | 2.364 | 2.248 | 80,024 |
| 2 / 2 | 1.742 | 1.614 | 79,892 |
| 4 / 4 | 2.770 | 2.511 | 80,096 |

Two workers improved total time by 1.36× on this workload. Four workers were slower than the reference on this host. The measured speedup applies to a transport-dominated single run. Dense positional relaxation and small runs can see little benefit.

### Contiguous transport and streamed export

Repeat the benchmark above with the optimized release and the `6b061ee` release as the reference. Both builds used the same Linux x86-64 host with an Intel Core i3-1115G4. Use seed 42 and one worker for the before-and-after comparison. The large-grid case uses the fixture generated by `tests/parallel-acceptance.py`. The authored case uses `examples/projects/assignment-2/model.soma` with `Steps = 144` and condition `baseline_untreated`. The table reports the median of three alternating runs per build. Measure phase and wall time from `timing.json` and peak RSS with GNU `time`.

| Case and metric | Reference | Optimized |
| --- | ---: | ---: |
| Large grid, field transport | 2.691 s | 0.964 s |
| Large grid, snapshot and export | 0.067 s | 0.033 s |
| Large grid, total | 2.831 s | 1.038 s |
| Large grid, peak RSS | 78,232 KiB | 46,188 KiB |
| Authored rules, exchange and removal | 0.249 s | 0.133 s |
| Authored rules, total | 1.381 s | 1.216 s |
| Authored rules, peak RSS | 6,728 KiB | 7,892 KiB |

The field stencil reads contiguous x rows and preserves the original operation order at every node. The VTK exporter writes bounded chunks from the sampled grid. The authored neighbor index reduces rule-phase time in the tested model and adds an index allocation for that phase. Whole-run times varied between benchmark rounds, especially for the authored fixture. Both fixtures reproduced the reference `results` and `vtk` directories byte for byte. The updated large-grid fixture also matched at 1, 2, and 4 workers across three repeats each.

### Snapshot contacts CPU usage

On the same four-logical-CPU host, the dense tumor fixture with `SnapshotContacts = true` used **224% average CPU** with the automatic budget. One worker used 98%. Total time went from **3.40 s to 1.94 s**, and peak RSS was 26,152 KiB and 25,876 KiB respectively. The result and VTK trees matched byte for byte. The measurements compare the same snapshot solver at both budgets. Small runs and ordered phases can still leave CPUs idle.

```sh
work=$(mktemp -d)
sed 's/^    Threads = 1$/    SnapshotContacts = true/' \
  tests/fixtures/engine/tumor-spheroid/model.soma > "$work/model.soma"
for threads in 1 all; do
  /usr/bin/time -f '%e seconds, %P CPU, %M KiB' target/release/somasim run \
    "$work/model.soma" "$work/$threads" --condition normal --threads "$threads"
done
diff -rq "$work/1/results" "$work/all/results"
diff -rq "$work/1/vtk" "$work/all/vtk"
```
