# Verification and packaging

Install [cargo-nextest](https://nexte.st/docs/installation/pre-built-binaries/) and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your platform.

```sh
cargo fmt --all --check
cargo nextest run --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo build --locked --release -p somasim-cli
pnpm --dir apps/desktop install --frozen-lockfile
pnpm --dir apps/desktop run build
tests/baseline.sh target/release/somasim
tests/cell-division-smoke.sh target/release/somasim
tests/benchmark.sh target/release/somasim
```

The [frozen engine baseline](development/baseline.md) describes the reference platform and exact-output check.

The Rust tests cover cell division and mechanics, oxygen diffusion and response, spatial candidates, run supervision, and archived viewer data. The benchmark runs the full tumor and immune example under both conditions and reports wall time, peak RSS, and endpoint counts on Linux. The timer includes simulation and export.

Use release builds for all performance benchmarks. For the CLI, use `target/release/somasim` from the build above. For Studio, use a release package or launch it with `pnpm --dir apps/desktop tauri dev --release`. When comparing CLI and Studio timings, use the same host, engine revision, model inputs, condition, seed, and thread count. Repeat each run and compare median timings.

A release run of the bundled 30-minute tumor and immune model produced these endpoints with seed 42.

| Supply | Initial cells | Final cells | Arrested at minute 30 |
| --- | ---: | ---: | ---: |
| Normal | 1,100 | 31,960 | 0 |
| Reduced | 1,100 | 1,098 | 998 |

Run `pvpython tests/rust-vtk-smoke.py RUN_DIR` to check the cell and oxygen time series in ParaView. The smoke test compares physical times, cell IDs, and oxygen ranges against the viewer snapshots.

## Desktop package

### Run the release executable locally

From the repository root, build Studio with its frontend embedded and then launch it.

```sh
pnpm --dir apps/desktop tauri build --no-bundle
./target/release/somasim-studio
```

`tauri dev --release` uses the optimized Rust profile and still loads the frontend from the Vite server at `127.0.0.1:1420`. Both commands can write to the same `target/release/somasim-studio` path. If opening the executable shows **Connection refused**, rebuild it with `tauri build --no-bundle` before opening it again.

### Build an installer

From the repository root, use Tauri's target for the host distribution.

```sh
pnpm --dir apps/desktop tauri build --bundles rpm
pnpm --dir apps/desktop tauri build --bundles deb
```

The packages contain the Rust simulator. With `tauri-driver` running under a supported Linux desktop display, `python3 tests/studio-smoke.py /usr/bin/somasim-studio --full` exercises a packaged app. The test uses the bundled YAML examples and checks results, playback, reopening, and cancellation.

Inspect a failed run with `somasim inspect RUN_DIR --logs`. Use a fresh output directory when retrying. To reproduce a seeded simulation, use the same engine build, platform, and input files.
