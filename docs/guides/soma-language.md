# Write a Soma model

A `.soma` file describes what is in a biological simulation, how agents behave, and which conditions to compare. SomaSim resolves the declared names and units, then advances the model in fixed time steps. The [syntax reference](../../crates/language/README.md) lists the available forms.

| To describe… | Use… | Example |
| --- | --- | --- |
| The space and its chemical fields | `ENVIRONMENT` | A tissue region with a nutrient grid |
| The properties and behavior of one type | `CELL` or `AGENT` | A bacterium grows, divides, and consumes nutrient |
| The starting agents | `POPULATION … OF …` | Seed 24 bacteria around a point |
| Time and sampling | `EXPERIMENT` | Step once per minute and save every second step |
| The scenario to run | `CONDITION` | Supply nutrient in one run and turn off supply in another |
| What to record | `MEASUREMENTS` | Count bacteria and average nutrient inside the tissue |

## A complete example

This version of the [kidney project](../../examples/projects/bacteria-kidney/model.soma) adds measurements and uses condition inheritance. Save it as `kidney.soma`.

```soma
ENVIRONMENT:
    Bounds = [-16, 16] um

    Field nutrient:
        Resolution = 17
        Diffusion = 0.25 um2/min
        Decay = 0 1/min
        Boundary = @ZeroFlux

    Region kidney_tissue = Box:
        Min = [-10, -10, -10] um
        Max = [10, 10, 10] um

CELL bacterium:
    Diameter = 1 um
    Growth = 0.2 um3/min
    DivideAt = 1.3 um
    FieldRule nutrient:
        Consume = 0.06 uM/min
        ArrestBelow = 1 uM

POPULATION colony OF bacterium:
    Count = 24
    Center = [0, 0, 0] um
    Radius = 4 um
    Region = kidney_tissue

EXPERIMENT:
    Seed = 42
    SnapshotContacts = true
    TimeStep = 1 min
    Steps = 12
    SnapshotInterval = 2

CONDITION supplied:
    For nutrient:
        Initial = 0.3 uM
        In kidney_tissue:
            Source = 3 uM/min

CONDITION unsupplied EXTENDS supplied:
    For nutrient:
        In kidney_tissue:
            Source = 0 uM/min

MEASUREMENTS:
    Count colony In Environment
    Mean nutrient In kidney_tissue
```

## Validate and run

In Studio, open the file in the editor, choose **Validate**, select a condition, and run it. From the repository root, with the example saved there, use the same source through the CLI:

```sh
cargo build --locked --release -p somasim-cli
target/release/somasim validate kidney.soma
target/release/somasim run kidney.soma kidney-supplied --condition supplied
target/release/somasim run kidney.soma kidney-unsupplied --condition unsupplied
```

Each run needs a fresh output directory. The CLI also accepts a [portable `.somaproj` archive](soma-project.md). The run preserves the exact model in `inputs/model.soma` and records its language version in `run.json`. In this example, both runs start with 24 cells. At minute 12, the supplied colony has 192 cells and the unsupplied colony has 24.

## Environment

`Bounds = [-16, 16] um` sets the same limits on all three axes. The engine confines each full sphere to the cube after seeding, movement, growth, division, and contact. Geometry uses the length written after the coordinates. For example, `[0, 0, 0] um` gives the origin in micrometers.

## Named fields

A **field** is a spatial grid of concentrations. `Resolution = 17` gives 17 nodes per axis in this example. `Diffusion` spreads concentration between neighboring nodes and `Decay` removes it at a first-order rate. The condition's `Initial` sets the starting concentration.

| Boundary policy | What happens at the six faces |
| --- | --- |
| `@ZeroFlux` | No transport through the outer faces. Face nodes can still change through exchange, regional supply, and internal transport. |
| `@FixedConcentration` | Face nodes stay at the concentration named by the condition's `Boundary` setting and reject cell exchange. |

`Consume` and `Secrete` accept concentration rates such as `uM/min` or amount rates such as `fmol/min`. Amount rates use the receiving grid node's volume to convert amount to concentration. Uptake is limited to the available concentration at commit time. A cell senses the field before exchange and transport, so it can observe their effects on the following step. [Coupled exchange example](../../tests/fixtures/language/coupled.soma) · [Transport equations](../engine/world-transition.md#mathematical-specification)

## Microenvironment regions

A **region** names part of the domain. Define a box with `Min` and `Max`, or a sphere with `Center` and `Radius`. The surface counts as inside. The same region can constrain founder placement, supply a field, or select where to measure.

- `Region = kidney_tissue` in a population requires each seeded sphere to fit within the region. Agents can leave it during the run.
- `In kidney_tissue:` inside a condition sets `Initial` or `Source` at writable grid nodes in the region. Sources add where regions overlap. The last applicable initial concentration wins.
- `In kidney_tissue` on a count selects free agents whose centers are within the region at sampling time.

## Cells

`CELL bacterium` defines how each bacterium behaves. `POPULATION colony OF bacterium` sets the number and placement of founders. Define a second population of the same type to use the same behavior at a different location. Each agent has its own stable ID.

In the example, `Growth` adds volume per minute and `DivideAt` sets the division diameter. The default division splits volume equally and picks a seeded axis. `ArrestBelow` pauses active movement and growth below 1 µM while allowing field exchange. A configured death threshold takes precedence over arrest. Use `AGENT` for types with authored state and rules that need no native cell growth or division. [Cell mechanisms and inheritance](../../crates/language/README.md#growth-and-division)

## Experiment

`TimeStep × Steps` gives the simulated duration. `SnapshotInterval` counts **steps**, so this example saves every two minutes. Step zero and the final step are always saved. `Seed` sets the run's randomness, including founder placement and stochastic rule draws.

`Threads` is an optional CPU worker request. `SnapshotContacts = true` selects snapshot-based contact relaxation. The optional `SphericalMechanics` block selects the [pinned force preset](../../library/mechanics/biodynamo-sphere-v1.toml) with a displacement cap and optional interaction margin. Use one contact solver per experiment. The engine rejects a step exceeding 250,000 live agents before committing births. [CPU workers and batches](../engine/parallel-execution.md)

## Shared condition settings

Use `EXTENDS` to vary one part of a scenario. In the example, `unsupplied` inherits the same starting concentration and sets the source to zero. A `SeedPopulation` block can override founder center, radius, or both for a condition. Omitted values retain their inherited settings. The parent can appear later in the file. The first declared condition is selected by default.

When several regions use the same settings, use `In [inlet_north, inlet_south]:` under the field's `For` block. Declare each region before or elsewhere in the model and list it at most once per field in each condition. Inherited regional entries keep their position and only the listed properties change. New entries append in source order. [Eight-condition example](../../examples/projects/assignment-2/model.soma)

## Writing shorter models

[Assignment 2](../../examples/projects/assignment-2/model.soma) uses shared field settings and two experimental factors. The following excerpts illustrate the same syntax. Inside `ENVIRONMENT`, write common grid settings once and override them inside a field.

```soma
    Fields:
        Resolution = 17
        Boundary = @ZeroFlux
        Decay = 0 1/min

        oxygen:
            Diffusion = 4 um2/min
        [tgf_beta, ifn_gamma, il_10]:
            Diffusion = 1 um2/min
            Decay = .0005 1/min
```

The three grouped fields have separate grids. The same list notation on `POPULATION [east, west] OF fibroblast:` gives each population its own identity and placement settings. A count of 20 creates 40 founders across the two populations.

Define a helper at the top level and pass observations into it. Soma checks the units of the arguments each time you call it. Adding a time to a concentration inside this helper would fail validation.

```soma
FUNCTION saturation(x, k):
    return x / (k + x)
```

Inside a cell with a dimensionless state slot named `response`, a rule can use the helper across lines.

```soma
    Rule sense:
        self.response = 0.9 * self.response
                      + 0.1 * saturation(field.oxygen, 10 uM)
```

For a comparison, put common initial values in one condition. Each factor choice changes only the settings it names. Here the experiment combines two starting layouts with two oxygen levels.

```soma
CONDITION base:
    Initial:
        oxygen = 40 uM
        [tgf_beta, ifn_gamma, il_10] = 0 uM

FACTOR layout:
    original:
        Default
    shifted:
        SeedPopulation east:
            Center = [12, 0, 0] um

FACTOR supply:
    normal:
        Default
    low:
        oxygen = 5 uM

EXPERIMENT:
    Seed = 42
    TimeStep = 1 min
    Steps = 120
    SnapshotInterval = 2
    Combine = layout * supply
```

Studio lists `original_normal`, `original_low`, `shifted_normal`, and `shifted_low` in that order. The base supplies their common settings and stays out of the list. Use the generated names with the CLI's `--condition` option.

## Measurements

| Measurement in the example | What you get |
| --- | --- |
| `Count colony In Environment` | The number of free agents in `colony`, including descendants of the founders. |
| `Mean nutrient In kidney_tissue` | The average of the nutrient values at grid nodes in the region. A region with no grid nodes yields a missing value. |

You can count by type, by named region, or inside containers. Use `Where` to filter by a Boolean expression on each selected agent's completed state. Studio reads the saved series in the order they were declared. To inspect the fields themselves over time, open `vtk/field-<name>.pvd` in ParaView. [Measurement selectors](../../crates/language/README.md#measurement-selectors)

## Authored rules

Use an authored rule when each agent needs to make a local decision or remember a value. To record whether each bacterium sensed a low concentration, add this block inside `CELL bacterium`:

```soma
    State:
        nutrient_limited = false
    Rule record_supply:
        Observe:
            local_nutrient = Field(nutrient)
        Set State(nutrient_limited) = local_nutrient < 1 uM
```

Then add this line inside the existing `MEASUREMENTS` block:

```soma
    Count colony In Environment Where State(nutrient_limited)
```

`Observe` gives the starting field value a rule-local name. `Set State` records the resulting Boolean on that bacterium. At step zero the measurement sees the initial `false` values. At each later snapshot it sees the committed state from that step, based on the concentration sensed at its start. `When` guards actions and `Chance` or `Rate` can make action groups stochastic. [Rule and action syntax](../../crates/language/README.md#rules-and-actions) · [Executable lifecycle and containment example](../../tests/fixtures/language/measurements.soma)
