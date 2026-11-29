# Verification and packaging

[< Back to SomaSim Studio](../README.md) • [Documentation Hub](README.md)

Install [cargo-nextest](https://nexte.st/docs/installation/pre-built-binaries/) and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your platform.

```sh
cargo fmt --all --check
cargo nextest run --locked --release --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps --document-private-items
cargo build --locked --release -p somasim-cli
pnpm --dir apps/desktop install --frozen-lockfile
pnpm --dir apps/desktop run build
tests/baseline.sh target/release/somasim
tests/cell-division-smoke.sh target/release/somasim
tests/benchmark.sh target/release/somasim
python3 tests/engine-acceptance.py target/release/somasim
python3 tests/engine-sensitivity.py target/release/somasim
python3 tests/parallel-acceptance.py target/release/somasim
```

The [seeded replay guide](development/baseline.md) describes the release fixtures and byte-for-byte output check.

The Rust tests cover cell division and mechanics, oxygen diffusion and response, spatial candidates, run supervision, and archived viewer data. The benchmark runs the full tumor and immune example under both conditions and reports wall time, peak RSS, and endpoint counts on Linux. The timer includes simulation and export.

## CLI run lifecycle

Use `somasim project pack MODEL.soma PROJECT.somaproj` to initialize a project from a source document. Packing can save an unfinished draft. Both `somasim validate` and `somasim run` use the same source diagnostics for standalone models and project archives. Validation and condition selection happen before creating the run directory. Each run needs a fresh output path.

Use Ctrl+C or `somasim stop RUN_DIR` to request cancellation. When execution observes the request at a step boundary, the runtime publishes `cancelled` and saves any available timing report. When setup, simulation, or export fails, it publishes `failed` and records the diagnostic in `error`. A pending stop leaves that failure visible. Only a successful run exposes finalized results for playback.

`somasim inspect RUN_DIR --logs` prints the record to stdout and any available progress log to stderr. It still reports the terminal record when a failed run has no progress log. To check this contract separately from simulation benchmarks, run:

```sh
cargo nextest run --locked -p somasim-cli -p somasim-runtime
```

## Saved run formats and scientific exports

A successful run archives the exact authored model in `inputs/model.soma`. The run record identifies the condition, seed, time step, and engine and language versions. `resolved.json` records effective populations, rules, fields, region geometry, solver, execution settings, and physical units. Its own schema version governs that metadata document.

`results/index.json` carries the independent result `schema_version` for playback, the frame JSON files, counts CSV, and VTK exports. Playback interprets an untagged historical index as version 1 and rejects unknown explicit versions before decoding frames. `somasim inspect RUN_DIR` still reads run metadata independently. Use `somasim inspect RUN_DIR --results` to reopen the version-checked timeline headlessly.

Each sampled completed step supplies the cell PolyData, field ImageData, CSV row, and viewer frame. Position, diameter, origin and spacing use µm, field values use µM, and the PVD series and standalone dataset timestamps use minutes. Field arrays are x-fastest. `vtk/regions.json` lists the static regions and their length unit alongside the datasets.

From a clean checkout, run the archive relocation test to pack, edit, validate, run, and reopen a project twice. The CLI subprocesses have an empty PATH and compare the archived Soma, resolved settings, viewer results, and VTK data byte for byte.

```sh
cargo nextest run --locked --release -p somasim-cli \
  -E 'test(edited_founder_project_reopens_and_runs_identically_after_relocation)'
```

Run the ParaView readback on the coupled-field and extinction fixtures. Use fresh result directories.

```sh
cargo build --locked --release -p somasim-cli
target/release/somasim run tests/fixtures/language/coupled.soma coupled-readback
target/release/somasim run tests/fixtures/language/export.soma extinction-readback
pvpython tests/rust-vtk-smoke.py coupled-readback
pvpython tests/rust-vtk-smoke.py extinction-readback
```

The extinction fixture starts with one cell and an off-axis tracer pulse. It checks x-fastest placement, empty PolyData, continued field exports, and a final snapshot outside the regular sampling interval. ParaView 6.1.1 read back every sampled frame of the extinction, coupled-field, and founder-division runs.

### Scientific playback in Studio

To check authored chart creation, saved values, and both PNG modes through the installed app, run the native smoke test with the analytic measurement fixture and compare against the release CLI.

```sh
python3 tests/studio-smoke.py target/release/somasim-studio \
  --measurements tests/fixtures/language/measurements.soma --compare-cli target/release/somasim
```

Studio selects sampled steps from `results/index.json`. The vtk.js readers load the associated VTP and VTI bytes through the native bridge. Playback overlays the authored boxes and spheres from `vtk/regions.json`. Older runs without serial cell exports still use their saved JSON cells. VTK IDs are decoded independently of vtk.js's 32-bit connectivity arrays so 64-bit IDs retain their exact values.

Run the cross-reader comparison on either completed fixture. ParaView checks the full time series, cell IDs and values, counts, grid geometry, and region metadata. Its optional digest lets the Studio readers compare every field node byte for byte.

```sh
pvpython tests/rust-vtk-smoke.py extinction-readback tracer.sha256.json
node apps/desktop/tests/vtk-readback.mjs extinction-readback tracer.sha256.json
python3 tests/studio-smoke.py target/release/somasim-studio --playback extinction-readback
```

Run the last command with `tauri-driver` on a supported Linux display. It opens the exact extinction run, changes the field plane and slice index, and scrubs from a populated frame to the final empty frame and back. The field and static region remain inspectable after the colony has died.

The playback test also checks the rendered skybox presets, a cell's stable ID before and after scrubbing, its absence after extinction, and the tracer probe's saved value of 8 µM at grid node (1, 2, 3). To compare viewport latency, open the same dense release run in each build and time a jump to the final sample followed by repeated scrubs between the last two samples. Wait for the requested frame to render and use the same display and rendering backend in both builds.

Studio draws once after applying the layers and display settings from a viewer update. Palette, opacity, skybox, and ruler edits leave the camera bounds alone. A revisited unfiltered frame reuses its full-sphere bounds, and field snapshots reuse the current color transfer function while the palette and range match. The playback smoke test hides and reopens a cached field slice and checks its concentration scale and probe value again.

Check startup in development as well as in the packaged executable when changing viewer dependencies. With the debug executable built and its development server stopped, start Vite with a fresh dependency cache and run the same playback smoke test against the debug binary.

```sh
# Terminal 1, from the repository root
pnpm --dir apps/desktop dev --force

# Terminal 2, with tauri-driver running
python3 tests/studio-smoke.py target/debug/somasim-studio --playback extinction-readback
```

## Release performance

Use release builds for all performance benchmarks. For the CLI, use `target/release/somasim` from the build above. For Studio, use a release package or launch it with `pnpm --dir apps/desktop tauri dev --release`. When comparing CLI and Studio timings, use the same host, engine revision, model inputs, condition, seed, and thread count. Repeat each run and compare median timings.

### Profile a model

On Linux, put `cargo-nextest`, `hyperfine`, `flamegraph`, and `perf` on your PATH. With permission to record user-space perf events, run the opt-in release profiling test from the repository root.

```sh
cargo profile-model
SOMASIM_PROFILE_MODEL=tests/fixtures/engine/tumor-spheroid/model.soma SOMASIM_PROFILE_CONDITION=normal cargo profile-model
```

The default is the bundled founder division `model.soma`. Set `SOMASIM_PROFILE_MODEL` to a model or project path relative to the repository root or an absolute path. Omit `SOMASIM_PROFILE_CONDITION` to use the model's first condition. The existing `cargo profile-division` alias still works.

The command probes user-space perf recording before benchmarking. Hyperfine then runs one warmup and ten measurements with fresh temporary outputs. Its timings include creating a temporary directory and exporting results. Flamegraph profiles one separate simulation. The command prints its report directory under `runs/`, containing `hyperfine.json`, `perf.data`, `flamegraph.svg`, and the profiled `run/`. Open the 10,000-pixel-wide SVG in a browser.

#### Profiling build settings

The profiling alias always builds with release optimizations and debug information under `target/profiling/`. On x86-64 GNU/Linux, it passes `--no-rosegment` to the linker to improve stack unwinding with `lld`.

```sh
SOMASIM_PROFILE_MODEL=tests/fixtures/engine/tumor-spheroid/model.soma \
SOMASIM_PROFILE_CONDITION=normal \
cargo profile-model
```

Debug information helps resolve function names and source locations. The linker flag addresses a stack unwinding issue that can leave large `[unknown]` blocks in the graph. Open the saved `perf.data` with `perf report -i PATH_TO_PERF_DATA` or Hotspot to inspect the call tree. [Flamegraph Linux notes](https://github.com/flamegraph-rs/flamegraph#linux)

#### Troubleshoot perf permissions

If the probe reports a permission error, try the same recording from a regular terminal on the Linux host.

```sh
probe_dir=$(mktemp -d)
perf record -e task-clock:u -F 997 --call-graph dwarf --user-callchains \
  -o "$probe_dir/perf.data" -- true
```

Linux normally allows per-process user-space events at `perf_event_paranoid=2`. The `:u` event modifier restricts samples to user space. The `--user-callchains` flag also excludes kernel callchains. If the recording still fails on the host, check the host's performance-monitoring policy before repeating the benchmark. [Linux perf access controls](https://www.kernel.org/doc/html/latest/admin-guide/perf-security.html#unprivileged-users)

A release run of the bundled 30-minute tumor and immune model produced these endpoints with seed 42.

| Supply | Initial cells | Final cells | Arrested at minute 30 |
| --- | ---: | ---: | ---: |
| Normal | 1,100 | 31,960 | 0 |
| Reduced | 1,100 | 1,098 | 998 |

## Desktop package

### Run the release executable locally

From the repository root, build Studio with its frontend embedded and then launch it.

```sh
pnpm --dir apps/desktop tauri build --no-bundle
./target/release/somasim-studio
```

`tauri dev --release` uses the optimized Rust profile and still loads the frontend from the Vite server at `127.0.0.1:1420`. Both commands can write to the same `target/release/somasim-studio` path. If opening the executable shows **Connection refused**, rebuild it with `tauri build --no-bundle` before opening it again.

### Build an installer

From the repository root, use Tauri's target for the host distribution. For distribution builds, remap build-machine source paths before compiling. The unit separator in `CARGO_ENCODED_RUSTFLAGS` keeps each path mapping intact even if the checkout path contains spaces.

```sh
(
  release_config="$(pwd -P)/apps/desktop/src-tauri/tauri.release.conf.json"
  export CARGO_ENCODED_RUSTFLAGS="$(printf '%s\037%s' \
    "--remap-path-prefix=$(pwd -P)=/somasim-source" \
    "--remap-path-prefix=$HOME=/build-home")"
  pnpm --dir apps/desktop tauri build --config "$release_config" \
    --bundles rpm --no-binary-patching -- --locked
)
```

Use `--bundles deb` on a Debian-based target. The release configuration includes upstream frontend license texts from the locked pnpm dependencies. Extract the candidate before publishing and inspect the full payload, including the embedded application assets, for private build paths, credentials, and generated simulation outputs. See the [release candidate guide](release.md).

### Verify Studio authoring and runs

With `tauri-driver` running under a supported Linux desktop display, exercise the built executable or pass the path to the installed Studio. Build the release CLI from the same checkout for the comparison.

```sh
cargo build --locked --release -p somasim-cli
python3 tests/studio-smoke.py target/release/somasim-studio --full --compare-cli target/release/somasim
```

The test switches between Simulation and Editor with the keyboard, checks syntax colors in both themes, and verifies that tab switches preserve the draft and playback position. It filters and expands the outline, then jumps to a nested field declaration. It uses the top toolbar to create a project, save an incomplete draft, and reopen it. Ctrl+Enter reports a diagnostic after a Unicode comment and starts a run after the draft is corrected. The test checks that the editor requests only bundled or local resources. It also previews seeded populations and regions, chooses a condition, checks progress, cancels a run, and retries. The CLI comparison checks resolved settings, archived source, sampled results, and VTK files byte for byte.

Inspect a failed run with `somasim inspect RUN_DIR --logs`. Use a fresh output directory when retrying. To reproduce a seeded simulation, use the same engine build, platform, and input files.

### Compare saved runs and verify a packaged Studio

In Studio, open **Run files → Compare saved runs** and enter two completed run directories. Use the open run for either side or swap A and B to reverse the comparison. The summary reports the number of shared snapshot times and the difference B − A at the latest shared time. The table uses exact elapsed minutes from the saved indexes. It omits unmatched times and preserves missing measurement values. Shared populations match by name. Authored measurements match by label and unit, so compare identical definitions when interpreting differences.

Use the release CLI and the same packaged binary for both smoke-test sessions. Keep the fixture directory and the first session's saved run directory available for the restart check.

```sh
fixture=$(mktemp -d)
cp examples/projects/assignment-2/assignment-2.somaproj "$fixture/tumor.somaproj"
sed -e 's/Steps = 2016/Steps = 4/' -e 's/SnapshotInterval = 72/SnapshotInterval = 2/' \
  examples/projects/assignment-2/model.soma > "$fixture/tumor.soma"
target/release/somasim project update "$fixture/tumor.somaproj" "$fixture/tumor.soma"

sed -e 's/TimeStep = 1 min/TimeStep = 0.5 min/' -e 's/Steps = 12/Steps = 24/' \
  -e 's/SnapshotInterval = 2/SnapshotInterval = 6/' \
  examples/projects/bacteria-kidney/model.soma > "$fixture/unsupplied-cadence.soma"
target/release/somasim run "$fixture/unsupplied-cadence.soma" "$fixture/unsupplied-cadence" --condition unsupplied

dpkg-deb -x 'target/release/bundle/deb/SomaSim Studio_1.0.0_amd64.deb' "$fixture/package"
python3 tests/studio-smoke.py "$fixture/package/usr/bin/somasim-studio" --acceptance "$fixture"
python3 tests/studio-smoke.py "$fixture/package/usr/bin/somasim-studio" --compare-saved "$fixture"
```

The acceptance test fixes an invalid founder growth rule and verifies the resolved growth rate. It also runs the shortened authored NSCLC project and the kidney project, scrubs a saved frame, checks VTK output, saves a PNG for each model, and cancels a separate run. A new Studio session reopens the kidney run. The two kidney conditions have different time steps and sampling intervals. Their shared times are 0, 6, and 12 minutes. The expected 12-minute comparison is 192 supplied cells, 24 unsupplied cells, and a difference of −168 cells.
