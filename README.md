# SomaSim

SomaSim turns three YAML files into a CPU BioDynaMo simulation. The CLI and SomaSim Studio share the model validator, compiler, and runtime. Studio edits model parameters and plays back 3D cell snapshots derived from the engine's ParaView exports.

## Run the tumor spheroid

On an x86-64 Linux host, install Rust 1.90 or newer and rootless Podman, then build the pinned Ubuntu 20.04 engine image.

```sh
podman build -t localhost/somasim-biodynamo:v1.04 backends/biodynamo
cargo build --locked -p somasim-cli
target/debug/somasim validate models/tumor-spheroid
mkdir -p runs
target/debug/somasim run models/tumor-spheroid runs/normal --condition normal
target/debug/somasim run models/tumor-spheroid runs/reduced --condition reduced
```

Each run needs a new output directory. Git ignores the `runs/` directory, where run logs can contain local paths. Use `somasim inspect runs/normal --logs` to inspect the record and recent log. Use `somasim stop runs/normal` in a second terminal to cancel an active run, or press Ctrl+C in the foreground CLI. See `somasim --help` for generation, build, and start commands.

## Launch Studio

Install Node.js 22, pnpm 12.7.0, and the [Tauri Linux prerequisites](https://v2.tauri.app/start/prerequisites/#linux). Studio uses the same Podman image as the CLI.

```sh
cd apps/desktop
pnpm install --frozen-lockfile
pnpm tauri dev
```

Choose **Load example** to restore the bundled model, enter a new directory and **Save as new copy**, then open and edit the copy in the YAML editor. **Validate** populates the condition selector. **Run model** starts a new run, and the timeline appears when conversion finishes. Use **Open run** with a saved run path to inspect it again. The viewer supports drag to orbit and scroll to zoom.

Build a Debian package on Ubuntu 24.04 using `pnpm tauri build --bundles deb` from `apps/desktop`. The package uses the separately built rootless Podman image.

## Documentation

- [Model authoring and spheroid assumptions](docs/model.md)
- [Source files and runtime contracts](docs/source.md)
- [Reference toolchain, verification, and troubleshooting](docs/verification.md)

The spheroid is an illustrative computational experiment. Its parameters have no clinical calibration.
