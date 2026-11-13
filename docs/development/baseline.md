# Frozen engine baseline

This baseline records the engine at source revision `7c04feba741292440f04aa3ff8927d38bc3d2a39`. The [fixture directory](../../tests/fixtures/baseline) contains exact YAML input copies and SHA-256 manifests of the input and output files. The full generated run directories stay local. The manifests contain relative paths and cover every input YAML, viewer JSON, counts CSV, VTK dataset, and VTK time-series index.

## Reproduce and check

From the repository root on Linux, use Bash, GNU coreutils, and GNU Time.

```sh
cargo build --locked --release -p somasim-cli
tests/baseline.sh target/release/somasim
tests/benchmark.sh target/release/somasim
```

The baseline checker runs the frozen input copies in temporary directories. The benchmark times the working tumor example, whose inputs matched the frozen copies at capture. For timings against the reference revision, run the benchmark with its unchanged model inputs.

| Fixture | Seed | Snapshots | Final time (min) | Initial cells | Final cells | Final arrested |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Cell division, `standard` | 42 | 61 | 120 | 1 | 128 | 0 |
| Tumor spheroid, `normal` | 42 | 7 | 30 | 1,100 | 31,960 | 0 |
| Tumor spheroid, `reduced` | 42 | 7 | 30 | 1,100 | 1,098 | 998 |

## Repeatability criteria

- **Behavior-preserving changes:** Require an exact file set and byte-for-byte content on the recorded build platform and toolchain. The tolerance is zero. This covers every sampled time, cell count, position, field value, and export representation. Run metadata and logs are excluded because they describe the execution rather than the scientific results.
- **Numerical changes:** Define an independent expected result and tolerance before changing the algorithm. Use the [division and contact tests](../engine/cell-division.md) and [oxygen tests](../engine/oxygen.md) as starting points. Document any intended differences from the frozen outputs. Cross-platform byte equality has no verification coverage.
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
