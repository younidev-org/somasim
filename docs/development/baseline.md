# Seeded Soma replay and release measurements

The replay check runs the authored [founder project](../../examples/projects/cell-division/model.soma) and both conditions of the [tumor spheroid model](../../tests/fixtures/engine/tumor-spheroid/model.soma). Compare the archived Soma source, resolved settings, viewer snapshots, counts CSV, and VTK datasets and indexes across two invocations of the same release build.

## Reproduce and check

From the repository root on Linux, use Bash, GNU coreutils, and GNU Time.

```sh
cargo build --locked --release -p somasim-cli
tests/baseline.sh target/release/somasim
tests/benchmark.sh target/release/somasim
```

The script generates hashes in a temporary directory and compares the two runs. The table below records historical measurements at revision `7c04feba741292440f04aa3ff8927d38bc3d2a39`. Use that revision and its original inputs when comparing measurements.

| Fixture | Seed | Snapshots | Final time (min) | Initial cells | Final cells | Final arrested |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Cell division, `standard` | 42 | 61 | 120 | 1 | 128 | 0 |
| Tumor spheroid, `normal` | 42 | 7 | 30 | 1,100 | 31,960 | 0 |
| Tumor spheroid, `reduced` | 42 | 7 | 30 | 1,100 | 1,098 | 998 |

## Repeatability criteria

- **Behavior-preserving changes:** Require an exact file set and byte-for-byte content across repeated runs on the same build. The tolerance is zero. This covers every sampled time, cell count, position, field value, and export representation. Run metadata and logs are excluded because they describe the execution rather than the scientific results.
- **Numerical changes:** Define an independent expected result and tolerance before changing the algorithm. Use the [division and contact tests](../engine/cell-division.md) and [oxygen tests](../engine/oxygen.md) as starting points. Document any intended differences from the prior measurements. Cross-platform byte equality has no verification coverage.
- **Performance:** Treat wall time and peak RSS as descriptive measurements. Compare runs using the same revision, inputs, release profile, and host configuration.

## Recorded benchmark configuration

- Fedora 45 on x86-64, Linux kernel `7.3.3-300.fc45.x86_64`, glibc 2.44.
- Intel Core i3-1115G4, four logical CPUs available. Each simulation uses one thread.
- `rustc 1.99.0 (b940084d7)`, LLVM 23.1.1, Cargo 1.99.0. The build used the workspace release profile and the dependency versions in the revision's `Cargo.lock`.
- GNU Time measured the release CLI's simulation and export together. These are single-run measurements.

| Supply | Wall time (s) | Peak RSS (KiB) |
| --- | ---: | ---: |
| Normal | 2.78 | 24,620 |
| Reduced | 0.35 | 5,028 |
