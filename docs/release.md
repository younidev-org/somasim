# SomaSim Studio 1.0.0

[< Back to SomaSim Studio](../README.md) • [Documentation Hub](README.md)

## Install and run

On Fedora x86-64, install the system libraries and the locally built, unsigned RPM from its containing directory. The signature exception below applies only to that candidate. Open **SomaSim Studio** from the application menu or run `somasim-studio` from a terminal.

```sh
sudo dnf install gtk3 webkit2gtk4.1
sudo rpm --nosignature -i './SomaSim Studio-1.0.0-1.x86_64.rpm'
```

Studio bundles the Soma editor, viewer, and Rust simulator. Package installation may download system libraries. Authoring and simulation work offline once the package and its dependencies are installed. See [verification and packaging](verification.md) to build the installers and check the candidate on a target system.

To use the CLI, build it from the matching source checkout. Give each run a new output directory.

```sh
cargo build --locked --release -p somasim-cli
target/release/somasim run examples/projects/cell-division/cell-division.somaproj division-run \
  --condition standard --threads 1
target/release/somasim inspect division-run --results
```

## Sample projects

| Project | What to try |
| --- | --- |
| [Cell division](../examples/projects/cell-division) | Run the 120-minute founder model and scrub the colony timeline. |
| [Bacteria in kidney tissue](../examples/projects/bacteria-kidney) | Compare the supplied and unsupplied conditions at shared sample times. |
| [Assignment 2](../examples/projects/assignment-2) | Open the authored tumor model and inspect its oxygen, glucose, and population measurements across conditions. |

Use **New** or **Open** to author or reopen a `.somaproj`. Edit its single `.soma` model in the **Editor**, then select **Run model**. In **Simulation**, use **Run files → Copy VTK exports…** to save the exported datasets and time series elsewhere. Open `vtk/cells.pvd` and the field PVD files in ParaView.

## 1.0.0 engine acceptance

Release Nextest passed 129 tests with the opt-in profiler skipped. The sequential replay, biological acceptance, and grid and time-step sensitivity checks passed. The CLI reopened a saved 0.9.0 run. The project tests cover relocated archives and rejection of retired YAML inputs. [Verification commands](verification.md)

The coupled 129-node grid fixture produced byte-identical scientific files across three runs each with 1, 2, and 4 workers. Median release CLI runtimes on Fedora 45 x86-64 were 1.231 s, 1.260 s, and 1.214 s, with peak RSS around 45.4 MiB. The small timing difference between one and four workers in this run gives limited evidence of a speedup.

The extensibility check reused the lung fixture's tumor definition and seed 42 in two single-source projects. Both used a 6 µm seeding radius. The lung region spanned ±40 µm and the kidney region spanned ±10 µm on each axis. The expected effect of adding oxygen supply was growth beyond 24 founders in each region. Supplied runs finished with 48 and 41 cells respectively, while both unsupplied runs finished with 24 arrested cells. The runtime tests also add a field and population to the coupled signaling fixture, and the biological suite exercises a separate bacterial definition in the kidney example. [Biological fixtures](development/engine-acceptance.md#biological-fixture-acceptance-and-release-measurements)

## 1.0.0 package acceptance

The RPM passed native Studio tests from a fresh temporary installation on Fedora 45 x86-64. Offline authoring and execution with four workers passed with loopback only. A CLI replay selected from the saved worker settings matched the archived model, resolved parameters, viewer frames, and VTK exports byte for byte.

Studio recovered from an invalid draft, ran the founder, tumor, and kidney projects, saved PNGs and VTK data, and cancelled a separate run. A restart reopened the kidney run and compared conditions at shared sample times. vtk.js checked scrubbing through extinction, and ParaView 6.2.1 and vtk.js matched all seven cell and nutrient frames from the same packaged kidney run. The export contract uses minutes, µm, and µM. [Playback and readback procedure](verification.md#scientific-playback-in-studio)

The DEB was built and inspected on Fedora. Both installer payloads passed checks for private build paths, common credential markers, and generated run files, and both include the project license and notices. Debian and Ubuntu installation remain unverified.

## 0.9.0 release candidate verification

Fedora Linux 45 x86-64 is the verified installation target. The RPM was installed into a fresh prefix with a separate RPM database and launched with a fresh Studio profile against the host's GTK 3.24.52 and WebKitGTK 2.54.2. Offline editing and four-worker execution passed with only loopback networking. Packaged playback, measurements, PNG capture, invalid-input recovery, cancellation, and reopening after restart passed. ParaView 6.2.1 and vtk.js agreed on the saved kidney run's seven sampled frames, including cell IDs, counts, and field values. The supplied and unsupplied kidney runs aligned at 0, 6, and 12 minutes, with 192 and 24 cells at 12 minutes.

The DEB was built and inspected on Fedora. Installation and dependency resolution on Debian or Ubuntu remain unverified. Both payloads and the production frontend assets passed checks for private build paths, common credential markers, and generated run files. Both packages contain the same application executable.

Release Nextest passed 129 tests. The opt-in profiler was skipped. Formatting, Clippy with warnings denied, Rustdoc with warnings denied, and the production pnpm build passed. The Rust build reports future-incompatibility warnings for transitive `nom` and `quick-xml` versions. Vite reports large editor and viewer chunks.

The release CLI replayed founder division and both spheroid conditions with byte-identical saved scientific results. All six coupled sensitivity cases conserved 0.00032 fmol within 10⁻¹² fmol. The biological fixtures checked founder division, mixed populations, lung tumor, and kidney growth at multiple time steps and founder counts. [Verification commands](verification.md)

On an Intel Core i3-1115G4 with four available logical CPUs and Rust 1.99.0, the 129-node-per-axis coupled fixture produced byte-identical scientific files in three repeats each at 1, 2, and 4 workers. Timings are medians from the release CLI. Peak RSS is the maximum from GNU time for each worker setting.

| Effective workers | Runtime | Field transport | Peak RSS |
| ---: | ---: | ---: | ---: |
| 1 | 1.207 s | 1.111 s | 45.4 MiB |
| 2 | 1.497 s | 1.365 s | 45.3 MiB |
| 4 | 1.046 s | 0.918 s | 45.3 MiB |

Four workers cut runtime by about 13% on this fixture. Two workers took longer than the one-worker reference. In the separate dense spheroid smoke benchmark, one worker produced 31,960 cells under normal supply in 3.74 s at 26.8 MiB peak RSS. The reduced condition finished with 1,098 cells, 998 arrested, in 0.49 s at 6.6 MiB peak RSS. These timings describe the tested workloads on this host.

## CPU workers and numerical limits

- Studio defaults to **CPU workers → All available**. On the CLI, `--threads all` uses the logical CPUs available to the process and overrides a model's `Threads` setting. An explicit count from 1 to 64 is limited by that availability. One effective worker runs the sequential reference. See the requested and effective counts in `run.json` and `timing.json`. [Execution settings](development/parallel-execution.md)
- Field grids accept 3–256 nodes per axis and a combined budget of 256³ nodes across fields. For spacing `h`, timestep `Δt`, diffusivity `D`, and decay `λ`, transport requires `0 ≤ DΔt/h² < 1/6` and `6DΔt/h² + λΔt ≤ 1` with nonnegative decay. The domain must fit inside ±1,000,000 µm, with up to 250,000 live agents. These are input bounds. Practical runtime and memory depend on density, grid size, model rules, and snapshot frequency. [Numerical contract and tested ranges](development/engine-acceptance.md#valid-inputs-and-default-decisions)
- The coupled sensitivity fixture checks 9, 17, and 33 nodes per axis and timesteps from 0.125 to 1 minute. The multicore fixture covers 160 steps on a 129-node grid. The shipped tissue models use simplified spherical agents and authored regions with illustrative parameters. Treat outputs as examples of the specified rules. [Sensitivity checks](development/engine-acceptance.md#measured-sensitivity) · [Multicore acceptance](development/parallel-execution.md#multicore-acceptance)
- Parallel work covers eligible transport and spherical force evaluation. The ordered positional contact solver and lifecycle commits still run sequentially. Timing improvements depend on which phases dominate a run. [Phase contracts](development/parallel-execution.md)

## License and issue reports

SomaSim is distributed under [GPL-3.0-only](../LICENSE). See the [third-party notices](third-party-notices.md) for the bundled editor, renderer, and runtime components.

Report a reproducible issue with the SomaSim version, operating system, architecture, condition, seed, effective worker count, and exact steps. For simulation issues, share a minimal `.soma` and the relevant diagnostic or timing summary. Remove personal paths and private research inputs before attaching files. [Issue tracker](https://github.com/younidev-org/somasim/issues)
