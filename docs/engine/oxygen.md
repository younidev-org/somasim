# Oxygen-limited growth

[< Back to SomaSim Studio](../../README.md) • [Documentation Hub](../README.md)

From the repository root, run the small tumor-only example with either oxygen supply.

```sh
mkdir -p runs
cargo run --locked -p somasim-cli -- run tests/fixtures/engine/oxygen-spheroid/model.soma runs/oxygen-normal --condition normal
cargo run --locked -p somasim-cli -- run tests/fixtures/engine/oxygen-spheroid/model.soma runs/oxygen-reduced --condition reduced
```

In Studio, choose **Oxygen-limited spheroid**, select a condition, then choose **Run model** and **Play**. The counts table shows arrested cells and the current field range. Under **Run files → Open VTK exports**, open `cells.pvd` and `field-oxygen.pvd` in ParaView. The BioDynaMo results below are historical.

## Numerical contract

- [The oxygen grid](../../crates/core/src/environment/field.rs) stores concentrations in µM at `N³` equally spaced nodes with spacing `h = (max - min)/(N - 1)` in µm. All six faces hold the boundary concentration. The interior starts at the initial concentration. The explicit seven-point stencil applies diffusion and first-order decay. The [shared validator](../../crates/validator/src/lib.rs) requires `D*dt/h² < 1/6` and `6*D*dt/h² + decay*dt ≤ 1`. A uniform field without decay or uptake stays uniform exactly.
- [The scheduler](../../crates/core/src/scheduler.rs) samples the nearest node for each cell before any uptake. Each cell with an oxygen rule subtracts `consume_um_per_min * dt` in µM from its interior node, with a floor of zero. This rule is a concentration decrement per cell per step. Arrested cells and cells removed by low oxygen still contribute uptake for that step. Cells below the optional death threshold are removed. Other cells below the arrest threshold skip growth and division and can recover on a later step. Mechanical contact follows growth and division. Diffusion advances the field after uptake. Frame zero shows the seeded field and cells before rules execute.
- [The runtime adapter](../../crates/runtime/src/simulation.rs) writes sampled field ranges and arrest counts to JSON and CSV. Soma runs export named fields as VTK ImageData ordered x fastest, with timestamps in minutes and a time-series index such as `field-oxygen.pvd`. Existing archives may instead contain `oxygen.pvd`. [VTK XML format](https://docs.vtk.org/en/latest/vtk_file_formats/vtkxml_file_format.html)

## Comparison with BioDynaMo

Both engines use a fixed-edge explicit diffusion stencil and a concentration-decrement uptake rule. BioDynaMo maps cells to voxels by flooring positions and samples during its per-agent updates. Rust samples nearest nodes from the same pre-uptake field for every cell. The engines also use different seed generators and contact and division rules. [Pinned BioDynaMo closed-edge stencil](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/diffusion/euler_grid.cc) · [Pinned BioDynaMo voxel lookup](https://github.com/BioDynaMo/biodynamo/blob/1101305846c22f28cbfa5e8f538e76b7a9100f66/src/core/diffusion/diffusion_grid.cc)

The same bundled YAML, seed 42, and 30-minute duration produced the following endpoints. Initial oxygen grids and seeding parameters matched. The sampled starting coordinates differed between engines.

| Engine | Supply | Cells | Arrested | Oxygen range (µM) |
| --- | --- | ---: | ---: | --- |
| Rust | Normal | 384 | 0 | 33.7199–40 |
| BioDynaMo | Normal | 384 | 0 | 32.3206–40 |
| Rust | Reduced | 12 | 12 | 6.7068–8 |
| BioDynaMo | Reduced | 12 | 12 | 6.7235–8 |

In each engine the seven sampled counts were 12, 12, 24, 48, 96, 192, and 384 under normal oxygen. All 12 cells were arrested by the first post-start snapshot at minute 5 under reduced oxygen. These comparisons describe this model at the captured times.

For a file-level check, run `pvpython tests/rust-vtk-smoke.py runs/oxygen-normal`. The smoke test compares VTK timestamps, IDs, and oxygen ranges against the viewer snapshots.
