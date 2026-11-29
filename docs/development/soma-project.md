# Portable Soma projects

[< Back to SomaSim Studio](../../README.md) • [Documentation Hub](../README.md)

A `.somaproj` is a ZIP archive with two UTF-8 files at its root. The manifest names one model document. Newly packed projects use `model.soma`.

```toml
format_version = 1
language_version = 1
model = "model.soma"
```

The loader reads entries directly, accepts stored and Deflate compression, and checks entry headers and checksums. Format 1 reserves the archive for the manifest and model. The archive limit is 16 MiB, the decoded model limit is 8 MiB, and the decoded manifest limit is 16 KiB. The model filename must end in `.soma` and cannot contain a path separator. Future layouts and controls belong to a later format revision.

## Author and run a project

From the repository root, build the CLI and pack the founder example.

```sh
cargo build --locked --release -p somasim-cli
target/release/somasim project pack crates/language/examples/founder.soma founder.somaproj
target/release/somasim validate founder.somaproj
target/release/somasim run founder.somaproj founder-run --condition standard
```

Use a new destination with `pack` and a new run directory with `run`. Extract the model to a separate file for editing, then save it back with `update`.

```sh
target/release/somasim project source founder.somaproj > edited.soma
target/release/somasim project update founder.somaproj edited.soma
target/release/somasim validate founder.somaproj
```

Saving a project can preserve incomplete edits. Validation and execution both use the existing Soma parser and runtime. A successful run archives the authored model in `inputs/model.soma`. Move the entire `.somaproj` to move the project.

In Studio, expand **Model editor**, enter the path to a `.soma` or `.somaproj` file, and choose **Open**. Edit the document and choose **Validate** before running it. **Save as new copy** uses the extension of the destination path and protects an existing file from being overwritten.

## Insert a biological template

```sh
target/release/somasim project add-template founder.somaproj spherical-cell-v1
```

Insertion copies the definition and its version comment into the model and validates the result before saving. Add a `POPULATION` declaration to seed the new cell type, then edit its values directly in the model. The archive contains the inserted text, so reopening it does not require the template catalog.

| Template ID | Cell type | Provenance and applicability |
| --- | --- | --- |
| `spherical-cell-v1` | `spherical_cell` | Size and growth from the [founder example](../../crates/language/examples/founder.soma). Illustrates size-triggered division. |
| `tumor-v1` | `tumor` | Growth and oxygen response from the [lung fixture](../../tests/fixtures/engine/tumor-lung/model.soma). Requires a field named `oxygen` with a supply in each condition. |
| `bacterium-v1` | `bacterium` | Size and growth from the [kidney fixture](../../examples/projects/bacteria-kidney/model.soma). Illustrates spherical bacterial growth with a constant volume growth rate. |
| `oxygen-response-v1` | `oxygen_sensitive_cell` | Uptake, arrest, and death values from the [oxygen spheroid example](../../tests/fixtures/engine/oxygen-spheroid/model.soma). Requires an `oxygen` field and supply. |

`Diameter` and `DivideAt` are in µm, and `Growth` is in µm³/min. In the oxygen rules, `Consume` is a local concentration change in µM/min, and the arrest and death thresholds are in µM. These are illustrative parameters for the bundled mechanisms.

See the [bundled example projects](../../examples/projects/README.md) for runnable archives and their modeling assumptions.
