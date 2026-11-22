# SomaSim example projects

Each archive contains one editable Soma model and its manifest. The adjacent `model.soma` and `soma.toml` files are the readable source for the archive. From the repository root, run an example with the release CLI.

```sh
target/release/somasim validate examples/projects/cell-division/cell-division.somaproj
target/release/somasim run examples/projects/cell-division/cell-division.somaproj founder-run
```

| Project | Conditions | Modeling assumptions |
| --- | --- | --- |
| [Founder division](cell-division/cell-division.somaproj) | `standard` | One spherical cell grows at a constant volume rate and divides when it reaches the configured diameter. The uniform oxygen field is inert. |
| [Bacteria in kidney tissue](bacteria-kidney/bacteria-kidney.somaproj) | `supplied`, `unsupplied` | Generic spherical bacteria use the bundled size and growth values with a local nutrient rule. A box constrains seeding and defines the supplied condition's nutrient source. |
| [Assignment 2](assignment-2/assignment-2.somaproj) | Eight treatment and layout combinations | Four NSCLC founder layouts each run untreated and under 50% checkpoint blockade for 168 simulated hours. See the [experiment notes](assignment-2/README.md) for paired seeds, measurements, and approximations. |

The tissue boxes are idealized regions. Their shape and sources are illustrative, and the examples have no anatomical structures or blood flow.

Use `project update` to refresh an archive after editing its adjacent model. See the [portable project guide](../../docs/development/soma-project.md) for archive editing and template units and provenance.
