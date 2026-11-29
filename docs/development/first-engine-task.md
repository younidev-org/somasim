# First engine task · Agent identity and step scheduling

[< Back to SomaSim Studio](../../README.md) • [Documentation Hub](../README.md)

The first implementation slice extracts and tests the agent lifecycle and step order before changing the biological equations. It builds on the working Rust CLI and authored Soma examples. The `.soma` parser and Studio editor can then target a defined execution contract.

## 1. Capture the baseline

The [seeded Soma replay check](baseline.md) documents the current repeatability check and the historical reference measurements. Run these commands from the repository root.

```sh
cargo nextest run --locked -p somasim-core -p somasim-cli
cargo build --locked --release -p somasim-cli
tests/cell-division-smoke.sh target/release/somasim
tests/benchmark.sh target/release/somasim
```

Keep the example inputs fixed and record the source revision, toolchain, platform, and seed when saving measurements. The scripts use temporary run directories. Saved artifacts and local paths belong outside Git.

| Fixture | Initial state | Expected result |
| --- | --- | --- |
| Cell division, `standard` | 1 founder, seed 42 | 61 snapshots from 0 to 120 minutes, 128 cells at minute 120 |
| Tumor spheroid, `normal` | 1,000 tumor cells and 100 immune cells, seed 42 | 31,960 cells and 0 arrested at minute 30 |
| Tumor spheroid, `reduced` | Same starting populations and seed | 1,098 cells and 998 arrested at minute 30 |

Check counts and snapshot times exactly on the same baseline build and platform. Compare repeated runs' viewer and VTK files while excluding run metadata and logs. For isolated numerical checks, use the [division and contact contract](../engine/cell-division.md) and [oxygen contract](../engine/oxygen.md). The spheroid totals characterize the baseline implementation. Independent tests govern intentional scientific changes.

## 2. Trace the reference implementation

Start with the [BioDynaMo study notes](../research/biodynamo.md). For one step, follow which operation reads or mutates the agent set, when additions and removals become visible, how ID lookup survives storage changes, and when the snapshot is sampled. Write down the corresponding Rust decisions before moving code.

## 3. Implement and verify one slice

- [x] Cover survivor IDs and daughter activation after removal, step-zero and off-interval final snapshots, and repeatable exports with a fixed seed. Existing tests cover removal before uptake and capacity failure.
- [x] Extract the ordered phases into [`scheduler.rs`](../../crates/core/src/scheduler.rs) and the cell representation into [`state/agent.rs`](../../crates/core/src/state/agent.rs). The colony retains its monotonic ID counter and existing public entry points. Add lookup machinery when a behavior or observation needs it.
- [x] Rerun the three baseline models. The viewer JSON, counts CSV, and VTK exports matched byte for byte on the same build platform.
- [x] Run the workspace Nextest suite, Clippy, formatting check, and pnpm build. Record the verified slice in the [MVP checklist](../MVP_CHECKLIST.md).

Keep contact laws, environmental equations, parser syntax, and Studio changes in their own milestones.
