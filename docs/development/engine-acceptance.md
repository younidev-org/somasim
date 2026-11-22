# Sequential engine acceptance

This check covers the v0.3 mechanics and transport milestone. The [Soma replay check](baseline.md) verifies repeatability on the same build. The [coupled Soma fixture](../../tests/fixtures/language/coupled.soma) combines positional contact, mixed radii, sealed diffusion, amount-based secretion, and field-gated growth in one seeded run.

## Reproduce

```sh
cargo nextest run --locked --workspace
cargo build --locked --release -p somasim-cli
tests/baseline.sh target/release/somasim
python3 tests/engine-sensitivity.py target/release/somasim
```

The [mechanics tests](../../crates/core/tests/unit/mechanics.rs) check empty, sparse, and dense worlds with mixed diameters, including a 96-cell coincident start. They check stable IDs, full-sphere confinement, and exact replay across six steps. Isolated force tests compare the pinned pair vectors, the analytic interaction cutoff, indexed forces against all pairs, and adherence and displacement limits. The [transport tests](../../crates/core/tests/unit/field.rs) independently check fixed face values, a sealed corner impulse, nonnegative concentrations, and amount conservation. The [Runtime replay test](../../crates/runtime/tests/scientific.rs) checks that the receiver starts arrested and later responds and grows. Its two invocations compare every file in the inputs, results, and VTK directories byte for byte.

## Contact and field signaling

The runtime acceptance test `contact_and_field_signaling_survive_model_reuse` adapts the coupled fixture. The sender's secretion diffuses before the receiver senses it, and the receiver later resumes growth. With an initially permissive field and a guaranteed contact kill, the receiver is marked from starting-position neighbor observations and skips sensing and uptake. The scheduler removes it during the exchange and fate commit. The sender still secretes. Interaction targets resolve to population IDs and field rules to declaration slots before stepping. This exercises SomaSim's fixed phase order for staged removal and exchange. [BioDynaMo scheduling reference](../research/biodynamo.md#2-scheduling-and-visibility)

Renaming the field, cell types, and populations while adding an unrelated field and population preserves the original trajectories and signal ranges. The test also checks the renamed target with killing enabled and rejects broken references and a missing interaction radius. [Runtime acceptance test](../../crates/runtime/tests/scientific.rs)

## Biological fixture acceptance and release measurements

Run the suite with Python 3 and GNU time on Linux. It checks endpoint counts or arrest behavior and repeats each case three times by default. It keeps simulated duration and physical snapshot cadence fixed across time steps. Founder scaling multiplies each population count without changing the seed geometry or field grid.

```sh
cargo build --locked --release -p somasim-cli
python3 tests/engine-acceptance.py target/release/somasim
```

| Fixture | Illustrative assumptions |
| --- | --- |
| [Founder division](../../examples/projects/cell-division/model.soma) | One 8 µm spherical founder grows at 16 µm³/min and divides at 10 µm. Equal splitting and a uniform unused oxygen field isolate a 120-minute growth trajectory. |
| [Mixed populations](../../tests/fixtures/engine/mixed-populations/model.soma) | Three groups of four 2 µm spherical cells. The attacker has a 5 µm encounter radius and unit kill probability for its target type. The near group is within reach at step one and the far group is 20 µm from the attackers' seed center. |
| [Lung tumor](../../tests/fixtures/engine/tumor-lung/model.soma) | An 80 µm wide box seeds 24 spherical tumor cells. The named tissue box supplies oxygen at 12 µM/min per mutable node in the supplied condition. Cells take up oxygen and arrest below 15 µM. The box and source approximate a supplied tissue region. |
| [Kidney bacteria](../../examples/projects/bacteria-kidney/model.soma) | A 20 µm wide box seeds 24 spherical bacterial agents. The supplied condition adds a generic nutrient at 3 µM/min per mutable node inside the box. Cells take up nutrient and arrest below 1 µM. The geometry and rates provide a controlled colony-growth example. |

All four use the existing positional contact solver and seed 42. The tissue cases run for 12 minutes with 17 nodes per axis and sealed outer faces. Tissue boxes constrain initial placement and regional supply. World walls govern subsequent motion. These are illustrative agent models with no organ anatomy, flow, vascular transport, or calibrated proliferation rates.

Measured on Linux with an Intel Core i3-1115G4, 7.3 GiB RAM, Rust 1.99.0, and one simulation thread. Each timing is the median runtime reported by the engine over three release runs, including setup and output. Peak RSS is the largest GNU time measurement across the three CLI processes.

| Fixture | Founders at 1× / 4× / 16× | Final cells at 1× / 4× / 16× | Runtime (ms) at 1× / 4× / 16× | Peak RSS (KiB) at 1× / 4× / 16× |
| --- | --- | --- | --- | --- |
| Founder division | 1 / 4 / 16 | 128 / 512 / 2,048 | 29.32 / 122.28 / 512.89 | 4,664 / 4,936 / 5,980 |
| Mixed populations | 12 / 48 / 192 | 8 / 32 / 128 | 0.66 / 1.27 / 4.48 | 4,336 / 4,408 / 4,424 |
| Lung tumor, supplied | 24 / 96 / 384 | 48 / 192 / 768 | 5.07 / 20.55 / 76.19 | 4,600 / 4,728 / 5,104 |
| Kidney bacteria, supplied | 24 / 96 / 384 | 192 / 768 / 3,072 | 9.01 / 41.73 / 163.41 | 4,736 / 5,000 / 6,780 |

At the original founder counts, the final cell totals for Δt = 1, 0.5, and 0.25 min were respectively 128 / 128 / 128 for founder division, 8 / 8 / 8 for mixed populations, 48 / 96 / 96 for the supplied lung model, and 192 / 192 / 192 for the supplied kidney model. The unsupplied tissue controls each retained all 24 founders in arrest at 1 min per step. Both finer lung runs permit a second division by minute 12. Growth is capped at division and a daughter first grows on the next step. Threshold timing and the number of contact sweeps per simulated minute both depend on Δt. One matching count at two resolutions in time gives limited evidence about convergence. At 16× founders, two lung cells were arrested at the endpoint.

Increasing founders inside the same seed region changes crowding and contact work. These timings describe that workload and do not establish an asymptotic scaling law. Short runs are sensitive to process and I/O variability. The time-step sweep holds the spatial grid fixed and describes endpoint sensitivity under these settings. The separate coupled fixture below probes spatial resolution and amount conservation. [Numerical transition contract](world-transition.md#mathematical-specification)

## Measured sensitivity

These historical release CLI results use the spherical-force fixture, Rust 1.99.0, seed 42, one thread, and four simulated minutes in a 16 µm cube. The current script applies the same sweep to the [authored coupled fixture](../../tests/fixtures/language/coupled.soma), which uses positional relaxation and adds a fixed nutrient reservoir. The first four rows vary the timestep on one grid. The last three rows share the same timestep across grid resolutions. First active time is the first completed step at which the receiver is no longer arrested. Step zero precedes fate evaluation.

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
- Domain bounds must be increasing within ±1,000,000 µm. Initial cell diameter accepts 0.01 µm through the domain width, and the engine limits live agents to 250,000. Force settings accept a margin from 0 to 1,000,000 µm, repulsion and attraction from 0 to 10¹² model force units per µm, finite nonnegative adherence, and a finite positive normal displacement cap. These validation limits describe accepted inputs. The measured fixture and isolated tests establish the tested numerical behavior. See the [transition contract](world-transition.md) for boundary, exchange, and force semantics.
- The authored spheroid cases use positional relaxation and fixed concentration. Opting into forces changes position trajectories. Opting into zero flux changes face values and allows the field total to evolve without an exterior reservoir. In the coupled fixture at 0.5 min and nine nodes per axis, positional relaxation ended at 2.886092 µm separation and spherical forces at 4.828108 µm. Zero flux allows every face to evolve, while a fixed-zero condition holds those faces at zero.
- Keep the existing solver, sampling, and boundary defaults. Before any default change, establish acceptable error for a representative model under timestep and grid refinement, including the threshold timing and peak concentration that drive biological responses.

## Per-run timing report

Open `timing.json` at the run root for elapsed wall time in seconds. It records setup, engine stepping, snapshot generation and export, each scheduler phase, and field transport totals by field name. The transport total sums the per-field values. A field with no transport calls reports zero. Engine stepping includes scheduler and timing overhead, so phase totals can be smaller than the engine total. Total wall time covers the simulation runtime through export finalization, excluding initial run preparation and writing the timing report itself.

In Studio, click **Run model**, then expand **Run files → Timing report** after the run finishes. Studio displays the JSON saved in the run directory.

The report records completed steps, simulated minutes, and successfully exported snapshots. A run that fails or is cancelled after entering the simulation runtime attempts to write a partial report. Setup is null if it did not finish. Phase totals include completed work from any interrupted or rejected step. Use release builds when comparing timings. Timing reports are outside the scientific outputs compared during replay because wall time varies across runs. See the [benchmark instructions](../verification.md).

## Mechanics profiling

A release CLI run of `models/tumor-spheroid` under the `normal` condition, with seed 42 and one thread, completed 30 steps. On the profiling host, mechanics took 2.86 seconds. Linux `perf` sampled user-space task-clock time across the entire run and attributed approximately 43% of samples to `relax_contacts`, 27% to an iterator collection, and 12% to hashing. These are sampled function costs across the run, with inlining and symbol attribution affecting the breakdown. They point to contact relaxation and spatial lookup as candidates for closer measurement. This is one run on one host, so repeat measurements before evaluating an optimization.

To reproduce, build the release CLI and use a fresh output directory.

```sh
cargo build --locked --release -p somasim-cli
perf record -o /tmp/somasim-perf.data -e task-clock:u -- target/release/somasim run tests/fixtures/engine/tumor-spheroid/model.soma /tmp/somasim-profile-run --condition normal
perf report -i /tmp/somasim-perf.data --stdio --no-children
```

The report includes the whole process. The run's `timing.json` supplies the separate mechanics phase time. Profiling permissions and available events depend on the host.

## Sequential engine completion

The sequential engine supports spherical seeding, stable IDs, staged lifecycle and behavior effects, configurable division and chemotaxis, local killing, named scalar fields, regional supply, fixed concentration and zero flux, and positional or spherical force mechanics. The transition guide specifies the equations, effect precedence, visibility, and rejected-step behavior. The BioDynaMo guide records the intentional differences in scheduling, spherical mechanics, grid lookup, and default division placement. [World transition contract](world-transition.md) · [Pinned upstream comparison](../research/biodynamo.md)

### Release performance baseline for multicore work

Three release runs per case used seed 42 and one CPU thread on Fedora Linux 45 with an Intel Core i3-1115G4, 7.3 GiB RAM, and Rust 1.99.0. The sparse case used the coupled fixture with two founders, spherical forces, nine nodes per axis, eight steps at 0.5 min, and a sealed signal field with dimensionless diffusion coefficient 0.0125. The dense case used the bundled tumor spheroid under normal supply with 1,100 founders, positional relaxation, 18 nodes per axis, 30 steps at 1 min, and fixed 40 µM oxygen. Its dimensionless diffusion and decay coefficients were 0.1445 and 0.005. Each case reproduced resolved metadata, JSON/CSV results, and VTK files byte for byte across repeats.

| Phase | Sparse median (ms) | Dense median (ms) |
| --- | ---: | ---: |
| Setup | 0.547 | 0.655 |
| Scheduler validation | 0.00076 | 0.00814 |
| Local interactions | 0.00080 | 196.248 |
| Field sensing | 0.00311 | 8.181 |
| Capacity and active-effect staging | 0.00233 | 5.016 |
| Exchange and removals | 0.00235 | 12.628 |
| Movement, growth, and division | 0.00157 | 25.962 |
| Mechanics | 0.03239 | 5,412.214 |
| Field transport | 0.05985 | 2.910 |
| Snapshot and export | 0.942 | 68.379 |
| Runtime total | 3.612 | 5,802.609 |
| Maximum peak RSS (KiB) | 4,504 | 23,968 |

These columns contain independent medians. The cases differ in geometry, density, and contact solver. The table describes two representative workloads. Use the founder-count sweeps above for scaling with a fixed fixture. The sparse run yielded only four CPU samples, so phase timers are the useful evidence there. In the dense user-space task-clock profile, contact relaxation accounted for about 41% of samples, iterator collection for 28%, and hashing for 13%. The sampled iterator collects spatial candidate buckets used by neighbor queries. The profile covers the whole process. Dense contact and candidate enumeration give v0.9 a baseline, while the sparse force and transport case provides a small correctness reference. A dense spherical-force fixture will also be needed when measuring parallel force scaling. [Spatial index](../../crates/core/src/environment/spatial.rs)

### Run metadata and readback

A run that enters simulation setup and constructs a world writes `resolved.json`. Its metadata schema version and output schema version are independent. It records engine version, execution mode, threads, seed, condition, step interval, units, domain and region definitions, resolved population rules, initialized field settings, and mechanics. Declaration slots refer to the arrays in the same document. The exact authored sources remain under `inputs/`. Older runs continue to reopen through the existing run record and result readers.

The Linux release Studio smoke test ran the tumor normal condition, oxygen reduced condition, and an edited two-founder division model. Replaying each run's archived sources through the release CLI produced identical `resolved.json`, inputs, result JSON/CSV, and VTK files. Studio also reopened the results and exercised playback and cancellation. To repeat, start `tauri-driver` in a desktop session with WebKitWebDriver installed, then run:

```sh
pnpm --dir apps/desktop tauri build --no-bundle
python3 tests/studio-smoke.py target/release/somasim-studio --full --compare-cli target/release/somasim
```

Direct VTK XML readback agreed with the reopened JSON for all nine sparse and seven dense snapshots, including collection times, stable IDs, population indices, positions, diameters, arrest flags, and field extrema. The runtime acceptance test also reopens the coupled run through `Run::open` and checks its metadata and indexed frames.

The completion checks passed with 73 workspace Nextest tests, private-item Rustdoc, formatting, historical release output comparisons, the biological acceptance suite, and the coupled time-step and grid sweeps. The lung endpoint changes across the tested time steps, and the coupled receiver response depends on grid resolution. Tissue geometry, resource supply, and spherical agents remain illustrative approximations. Dense force scaling and multicore execution are tracked for v0.9. The locked VTK dependency chain still emits future compatibility warnings for `nom 3.2.1` and `quick-xml 0.22.0`. ParaView application readback remains a release check.
