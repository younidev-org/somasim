# SomaSim example projects

Each archive contains one editable Soma model and its manifest. The adjacent `model.soma` and `soma.toml` files are the readable source for the archive. From the repository root, run an example with the release CLI.

```sh
target/release/somasim validate examples/projects/cell-division/cell-division.somaproj
target/release/somasim run examples/projects/cell-division/cell-division.somaproj founder-run
```

| Project | Conditions | Modeling assumptions |
| --- | --- | --- |
| [Founder division](cell-division/cell-division.somaproj) | `standard` | One spherical cell grows at a constant volume rate and divides when it reaches the configured diameter. The uniform oxygen field is inert. |
| [Mixed populations](mixed-populations/mixed-populations.somaproj) | `standard` | A simplified contact rule removes any target within 5 µm at the start of a step. The rule uses probability one to make the near and far controls easy to verify. The background field is inert. |
| [Oxygen-limited growth](oxygen-limited-growth/oxygen-limited-growth.somaproj) | `normal`, `reduced` | The model varies initial and fixed-face oxygen. Uptake occurs at the local grid node and cells stop growing below a fixed threshold. |
| [Tumor in lung tissue](tumor-lung/tumor-lung.somaproj) | `supplied`, `unsupplied` | A box constrains seeding and defines a regional oxygen source in the supplied condition. The domain has sealed faces. The model uses the same verbatim `tumor-v1` definition as oxygen-limited growth. |
| [Bacteria in kidney tissue](bacteria-kidney/bacteria-kidney.somaproj) | `supplied`, `unsupplied` | Generic spherical bacteria use the bundled size and growth values with a local nutrient rule. A box constrains seeding and defines the supplied condition's nutrient source. |

The tissue boxes are idealized regions. Their shape and sources are illustrative, and the examples have no anatomical structures or blood flow. The mixed-population rule comes from the [engine contact fixture](../../tests/fixtures/engine/mixed-interactions). The tissue settings come from the [lung](../../tests/fixtures/engine/lung-tumor) and [kidney](../../tests/fixtures/engine/kidney-bacteria) engine fixtures.

Use `project update` to refresh an archive after editing its adjacent model. See the [portable project guide](../../docs/development/soma-project.md) for archive editing and template units and provenance.
