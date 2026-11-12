# Linux reference setup and verification

The engine image uses x86-64 Ubuntu 20.04 with GCC 9, CMake 3.27.9, Python 3.9.1, and BioDynaMo v1.04 at commit `1101305846c22f28cbfa5e8f538e76b7a9100f66`. The [Containerfile](../backends/biodynamo/Containerfile) downloads CERN's ROOT 6.22.06, ParaView 5.9.0, and Qt 5.12.10 archives. The upstream CMake build verifies the archive checksums. Ubuntu's Armadillo package supplies the C++11-compatible headers required by the pinned OptimLib. The upstream v1.04 installer rejected Fedora 45, so use Podman there to host the Ubuntu engine. [BioDynaMo v1.04 release](https://github.com/BioDynaMo/biodynamo/releases/tag/v1.04)

Install [cargo-nextest](https://nexte.st/docs/installation/pre-built-binaries/) to run the Rust suite.

```sh
cargo fmt --all --check
cargo nextest run --locked --workspace
cargo build --locked -p somasim-cli
podman build -t localhost/somasim-biodynamo:v1.04 backends/biodynamo
backends/biodynamo/tests/official-demos.sh
tests/engine-smoke.sh target/debug/somasim
tests/cell-division-smoke.sh target/debug/somasim
tests/benchmark.sh target/debug/somasim
```

The engine smoke test checks the seeded population, growth and division, arrest under reduced supply, fixed boundary diffusion with an inert marker, seeded repeatability, and stop. The benchmark prints hardware and the initial and final agent counts, BioDynaMo version, thread count, engine elapsed seconds, and peak RSS. It measures the simulation and native export, with build and viewer conversion outside the timer.

The reference run started each condition with 1,000 tumor cells and 100 immune cells. At 30 minutes, normal supply had 30,708 tumor cells, of which 1,585 were arrested. Reduced supply had 990 tumor cells, all arrested. Both runs retained 100 immune cells.

## Benchmark measurements

The normal-supply runs used BioDynaMo `v1.04.0-1101305`, seed 42, one OpenMP thread, and the Ubuntu 20.04 container. The host ran Fedora 45 on an Intel Core i3-1115G4 with four logical CPUs and 7.3 GiB RAM. Each row is one execution. Other verification ran on the same host.

| Initial agents | Final agents | Engine wall time (s) | Peak RSS (KiB) |
| ---: | ---: | ---: | ---: |
| 1,100 | 30,808 | 38.46 | 585,592 |
| 2,600 | 32,798 | 32.27 | 591,572 |
| 5,000 | 28,625 | 28.26 | 590,272 |

## Desktop package

To verify Studio on a clean Ubuntu 24.04 desktop, install the packaged `.deb` and build the reference engine image under the desktop user's rootless Podman account. Open Studio, save an example copy, change a population count, and validate and run it. Check the first frame count, play and scrub the timeline, and open the VTK exports. Reopen the run using its saved path. Launch a second run and stop it during the build.

The Linux CI workflow installs the Debian package on a separate Ubuntu runner. With `tauri-driver` running under an X11 display, `python3 tests/studio-smoke.py /usr/bin/somasim-studio --full` exercises the installed application. If you set `XDG_DATA_HOME` to isolate the test runs, build the Podman image under that same setting so Studio can find it.

## Troubleshooting

- **Image missing.** Build the image under the same user that launches SomaSim. Run `podman image exists localhost/somasim-biodynamo:v1.04` to check.
- **Build, run, or conversion failed.** Inspect the failing command in `run.log` using `somasim inspect RUN --logs`. Start a new directory after correcting the cause.
- **Native BioDynaMo installation.** Source the pinned engine's `bin/thisbdm.sh` and use the CLI's `--native` flag. Native mode also uses CMake, GNU `/usr/bin/time`, and `$ParaView_DIR/bin/pvpython`.
- **No 3D canvas.** Check WebGL support in the desktop environment. Counts and native VTK remain accessible.
- **Repeatability.** Use the same engine build, platform, seed, and thread count. The reference regression uses one thread.
