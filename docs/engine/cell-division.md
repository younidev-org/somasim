# Cell division and spherical contact

[< Back to SomaSim Studio](../../README.md) • [Documentation Hub](../README.md)

Run the existing 120-minute model from the repository root.

```sh
mkdir -p runs
cargo run --locked -p somasim-cli -- run examples/projects/cell-division/cell-division.somaproj runs/division-rust
```

In Studio, choose **Cell division**, then **Run model** and **Play**. Under **Run files**, **Open VTK exports** opens the export directory. Open `cells.pvd` in ParaView to load the time series. The comparison below is a reference measurement from an earlier implementation.

## Numerical contract

The engine records the seeded state at step zero. Each subsequent fixed step adds growth rate times elapsed minutes to cell volume. Growth is capped at the division threshold when present or at the maximum sphere diameter allowed by the world. With the default division settings, the retained parent and new daughter each take half the pre-division volume. Their centers move along a seeded random axis so the spheres initially touch before wall and contact corrections. An explicit division event can choose an unequal volume ratio and a fixed axis. It uses the BioDynaMo placement offsets before confinement and contact. Daughters first grow on the next step. [Division settings](../guides/soma-language.md#cells) Cell IDs begin at one, and daughters receive new IDs.

Cells are confined to the world with a radius-wide margin. The contact solver moves each overlapping pair apart by half its penetration depth along the center-to-center axis, then reapplies the wall constraint. Exact coincidences use a seeded axis. Each step performs at most 12 sweeps and skips contacts at or below the smaller of 0.01 µm and 1% of the smaller radius. Crowded or geometrically infeasible arrangements can retain overlaps. Repeatability applies to a fixed engine build and platform.

## BioDynaMo comparison

The reference is BioDynaMo commit `1101305846c22f28cbfa5e8f538e76b7a9100f66`. Its `Cell::Divide` uses a near-equal randomized volume ratio. SomaSim uses equal halves with independently implemented daughter placement. BioDynaMo computes forces and integrates displacement. The measured Rust solver resolves geometric penetration directly and has no adhesion force. Its own fixed-step order governs births and snapshots. Growth and sample timing follow the existing YAML conventions. These algorithms yield different contact trajectories.

Upstream source references: [cell lifecycle](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/agent/cell.h), [interaction forces](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/interaction_force.cc), [scheduler](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/scheduler.cc), [export adapter](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/visualization/paraview/adaptor.cc).

## Verification

The division test checks volume conservation to within `1e-10 µm³`. The dense-contact fixture checks that 16 initially coincident cells near a wall stay inside the domain and separate to within 0.1 µm of contact after four steps.

Both backends reached 128 cells at minute 120 using the original YAML. At minute 74 each had 16 cells. Counting pairs with more than 0.01 µm of penetration, BioDynaMo had 79 overlapping pairs and a maximum penetration of 6.9561 µm. Rust had zero above that threshold and a maximum penetration of 0.0095 µm. These measurements describe the two contact models on this fixture.

Two Rust runs with the same input produced identical viewer and VTK files. The CLI test runs with a path containing no external commands.

## Run files

- `inputs/` and `run.json` record the input Soma source, selected condition, engine version, seed, time step, thread count, and output paths.
- `results/` contains the viewer index, per-frame JSON, and `counts.csv`. Rust frames have stable cell IDs. Archived frames can omit them.
- `vtk/cells.pvd` indexes the full-resolution VTK PolyData files by simulated time in minutes. Points use micrometers. Point arrays carry `cell_id`, `diameter_um`, the zero-based `population` index from `run.json`, and the `arrested` flag. The inert field is summarized in the result index.
- `run.log` records progress. `somasim stop RUN_DIR` requests cancellation at the next step boundary.

The Rust engine does not load VTK or ParaView. For export verification, run `pvpython tests/rust-vtk-smoke.py runs/division-rust`. [VTK XML format](https://docs.vtk.org/en/latest/vtk_file_formats/vtkxml_file_format.html)
