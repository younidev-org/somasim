# Sequential engine acceptance

This check covers the v0.3 mechanics and transport milestone. The [frozen baseline](baseline.md) guards existing configurations. The [coupled fixture](../../tests/fixtures/engine/coupled-acceptance) exercises spherical forces, mixed radii, sealed diffusion, amount-based secretion, and field-gated growth in one seeded run.

## Reproduce

```sh
cargo nextest run --locked --workspace
cargo build --locked --release -p somasim-cli
tests/baseline.sh target/release/somasim
python3 tests/engine-sensitivity.py target/release/somasim
```

The [mechanics tests](../../crates/core/tests/unit/mechanics.rs) check empty, sparse, and dense worlds with mixed diameters, including a 96-cell coincident start. They check stable IDs, full-sphere confinement, and exact replay across six steps. Isolated force tests compare the pinned pair vectors, the analytic interaction cutoff, indexed forces against all pairs, and adherence and displacement limits. The [transport tests](../../crates/core/tests/unit/field.rs) independently check fixed face values, a sealed corner impulse, nonnegative concentrations, and amount conservation. The [CLI replay test](../../crates/cli/tests/rust_run.rs) checks that the receiver starts arrested, responds at step four, and grows, while both cells move under the force law. Its two invocations compare every file in the inputs, results, and VTK directories byte for byte.

## Measured sensitivity

These release CLI results use Rust 1.99.0, seed 42, one thread, and four simulated minutes in a 16 µm cube. The first four rows vary the timestep on one grid. The last three rows share the same timestep across grid resolutions. First active time is the first completed step at which the receiver is no longer arrested. Step zero precedes fate evaluation.

| Nodes per axis | Δt (min) | First active (min) | Final separation (µm) | Final receiver diameter (µm) | Final peak (µM) |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 9 | 1 | 3 | 4.914226 | 3.135279 | 27.382352 |
| 9 | 0.5 | 2 | 4.828108 | 3.167332 | 28.895968 |
| 9 | 0.25 | 1.5 | 4.788175 | 3.183118 | 29.625379 |
| 9 | 0.125 | 1.25 | 4.768952 | 3.190952 | 29.983690 |
| 17 | 0.125 | 0.375 | 4.770993 | 3.198749 | 97.688103 |
| 33 | 0.125 | 2 | 4.749317 | 3.094268 | 232.317574 |

All six VTK grids contained finite nonnegative values and conserved the expected final **0.00032 fmol** within `1e-12 fmol`. Peak concentration rises as secretion enters a smaller represented node volume. Nearest-node deposition and sensing can shift with cell positions and grid spacing, so threshold timing varies nonmonotonically. These measurements describe this fixture and provide a baseline for refinement studies.

## Valid inputs and default decisions

- Field resolution accepts 3–256 nodes per axis with an aggregate limit of 256³ nodes across fields. For spacing `h = width/(n − 1)`, the transport solver requires `0 ≤ DΔt/h² < 1/6`, `λΔt ≥ 0`, and `6DΔt/h² + λΔt ≤ 1`. The fixture uses diffusivity 0.1 µm²/min and zero decay. The finest tested grid uses `h = 0.5 µm` and `DΔt/h² = 0.05`.
- Domain bounds must be increasing within ±1,000,000 µm. Initial cell diameter accepts 0.01 µm through the domain width, and the engine limits live agents to 65,536. Force settings accept a margin from 0 to 1,000,000 µm, repulsion and attraction from 0 to 10¹² model force units per µm, finite nonnegative adherence, and a finite positive normal displacement cap. These validation limits describe accepted inputs. The measured fixture and isolated tests establish the tested numerical behavior. See the [transition contract](world-transition.md) for boundary, exchange, and force semantics.
- The frozen models retain positional relaxation and fixed concentration and match their saved SHA-256 manifests. Opting into forces changes position trajectories. Opting into zero flux changes face values and allows the field total to evolve without an exterior reservoir. In the coupled fixture at 0.5 min and nine nodes per axis, positional relaxation ended at 2.886092 µm separation and spherical forces at 4.828108 µm. Zero flux allows every face to evolve, while a fixed-zero condition holds those faces at zero.
- Keep the existing solver, sampling, and boundary defaults. Before any default change, establish acceptable error for a representative model under timestep and grid refinement, including the threshold timing and peak concentration that drive biological responses.

## Per-run timing report

Open `timing.json` at the run root for elapsed wall time in seconds. It records setup, engine stepping, snapshot generation and export, each scheduler phase, and field transport totals by field name. The transport total sums the per-field values. A field with no transport calls reports zero. Engine stepping includes scheduler and timing overhead, so phase totals can be smaller than the engine total. Total wall time covers the simulation runtime through export finalization, excluding initial run preparation and writing the timing report itself.

In Studio, click **Run model**, then expand **Run files → Timing report** after the run finishes. Studio displays the JSON saved in the run directory.

The report records completed steps, simulated minutes, and successfully exported snapshots. A run that fails or is cancelled after entering the simulation runtime attempts to write a partial report. Setup is null if it did not finish. Phase totals include completed work from any interrupted or rejected step. Use release builds when comparing timings. Timing reports are outside the frozen scientific output directories because wall time varies across runs. See the [benchmark instructions](../verification.md).

## Mechanics profiling

A release CLI run of `models/tumor-spheroid` under the `normal` condition, with seed 42 and one thread, completed 30 steps. On the profiling host, mechanics took 2.86 seconds. Linux `perf` sampled user-space task-clock time across the entire run and attributed approximately 43% of samples to `relax_contacts`, 27% to an iterator collection, and 12% to hashing. These are sampled function costs across the run, with inlining and symbol attribution affecting the breakdown. They point to contact relaxation and spatial lookup as candidates for closer measurement. This is one run on one host, so repeat measurements before evaluating an optimization.

To reproduce, build the release CLI and use a fresh output directory.

```sh
cargo build --locked --release -p somasim-cli
perf record -o /tmp/somasim-perf.data -e task-clock:u -- target/release/somasim run models/tumor-spheroid /tmp/somasim-profile-run --condition normal
perf report -i /tmp/somasim-perf.data --stdio --no-children
```

The report includes the whole process. The run's `timing.json` supplies the separate mechanics phase time. Profiling permissions and available events depend on the host.
