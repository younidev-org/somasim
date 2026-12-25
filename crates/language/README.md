# Soma syntax reference

This reference lists the syntax accepted by the standalone `.soma` model loader. Start with the [worked model guide](../../docs/guides/soma-language.md) to see how the blocks fit together. The [EBNF](src/grammar.ebnf) also includes proposed forms, listed under [implementation boundaries](#implementation-boundaries).

## Layout and names

| Topic | Syntax and constraints |
| --- | --- |
| Source | UTF-8. A block header ends in `:` and its body is indented with spaces. Blank lines and `#` comments do not affect indentation. The final newline is optional. |
| Lists and vectors | Use commas inside brackets, such as `[0, 0, 0] um`. Lists may span lines. Omit the trailing comma. |
| Keywords | Top-level keywords are uppercase. Property and construct names are case-sensitive, for example `TimeStep` and `SeedPopulation`. |
| Identifiers | Start with an ASCII lowercase letter. Use up to 64 lowercase letters, digits, underscores, or hyphens. `true`, `false`, and `exists` are reserved words. Use spaces around binary minus, as in `growth - rate`. |
| Names and references | Model declarations share a namespace. A name already used for a field, region, type, population, or condition cannot be reused for another declaration. Forward references are allowed. Rule and state names belong to their type. |

## Model declarations

| Form | Where it goes | What it defines |
| --- | --- | --- |
| `PARAMETERS:` | Top level | Optional compile-time bindings such as `grid_size = 17`. Names can refer to other parameters, including forward references. Cycles are errors. |
| `ENVIRONMENT:` | Top level, once | Cubic domain with required `Bounds = [low, high] um`, plus fields and regions. |
| `Field nutrient:` | In `ENVIRONMENT` | Scalar grid. Set `Resolution` in nodes per axis, `Diffusion`, `Decay`, and `Boundary = @ZeroFlux` or `@FixedConcentration`. |
| `Region tissue = Box:` | In `ENVIRONMENT` | Closed, axis-aligned box with vector properties `Min` and `Max`. |
| `Region tissue = Sphere:` | In `ENVIRONMENT` | Closed sphere with `Center` and `Radius`. |
| `AGENT name:` | Top level | A spherical agent type with `Diameter`, optional `MovementPerStep`, and optional authored state and rules. |
| `CELL name:` | Top level | An agent type with the additional native [cell mechanisms](#growth-and-division). |
| `POPULATION colony OF bacterium:` | Top level | Instantiate a concrete type with `Count`, `Center`, and `Radius`. Optional `Region` requires the full founder spheres to fit inside the region at seeding. Several populations can share a type. |
| `EXPERIMENT:` | Top level, once | Shared time, sampling, seed, and execution settings. |
| `CONDITION supplied:` | Top level, one or more | Named scenario with field supply and optional seed placement overrides. The first declared condition is the default. |
| `MEASUREMENTS:` | Top level | Optional named counts and field means evaluated at each saved snapshot, in source order. |

### Compact forms

See [Writing shorter models](../../docs/guides/soma-language.md#writing-shorter-models) for worked fragments. The existing long forms remain valid.

| Form | Meaning |
| --- | --- |
| `Fields:` in `ENVIRONMENT` | Share grid properties among nested field blocks. A field's explicit values take precedence. Defaults stay inside this block. |
| `Field [a, b]:` or `POPULATION [east, west] OF cell_type:` | Declare independent fields or populations in list order. All properties, including each population's count, apply to each name. |
| `Initial:` in a condition | Assign concentrations by field name or list. A separate `For` block may add regional settings or boundary values for the same field. Assign each initial value once. |
| Line continuation | Use parentheses across lines, or indent a continuation starting with or following `+`, `-`, `*` or `/`. Use spaces around subtraction. |
| `field.x`, `self.y`, `self.y = value` | Equivalent to `Field(x)`, `State(y)`, and `Set State(y) = value`. The usual observation and state update rules apply. `gradient(x)` aliases `Gradient(x)`. |
| `FUNCTION f(x, y):` | One indented `return` expression. Arguments shadow model parameters. Helper bodies are type-checked and expanded at each call. Pass runtime values explicitly. Calls may nest up to 16 levels. Recursion is rejected. |
| `FACTOR name:` | Each named choice contains condition overrides, direct initial assignments, or just `Default` to inherit all settings. |
| `Combine = layout * treatment` in `EXPERIMENT` | Use exactly one base `CONDITION` and every factor once. Generate up to 1,024 conditions in product order, with the rightmost choice varying fastest. The first generated condition is the default. Names join with underscores and must be unique valid identifiers. Conflicting field or seed overrides are errors. |

### Controls, named states, and observations

| Form | Meaning |
| --- | --- |
| `CONTROLS:` with `checkpoint_blockade = 0` | Defines a dimensionless default. The expression may refer to compile-time parameters. |
| `Control checkpoint_blockade = 0.5` | Overrides a declared control in a condition or factor choice. Overrides inherit through `EXTENDS`. Combining factors that override the same control is an error. |
| `control.checkpoint_blockade` | Reads the effective value in a rule or measurement predicate. Effective values are recorded in `resolved.json`. |
| `ENUM mode = [unpolarized, antitumor, protumor]` | Defines named values. Initialize a state slot with `mode.unpolarized` to infer its enum type. Assignments and equality comparisons require the same enum. Enum values do not support arithmetic or ordering. |
| `RegionGroup vessels = [vessel_sw, vessel_ne]` | Defines a named list inside `ENVIRONMENT`. Use `In vessels:` under a regional field supply. Each member must be a distinct declared region. |
| `tumor_count = Count cancer In Environment` | Gives a measurement a stable identifier for charts and exports. Bare `Count` and `Mean` still use their selector text as the label. |

### Type inheritance

| Form | Behavior |
| --- | --- |
| `AGENT child EXTENDS parent:` | Inherits from one `AGENT`. |
| `CELL child EXTENDS parent:` | Inherits from one `AGENT` or `CELL`. A child can replace inherited native properties. |
| `Abstract = true` | Makes the declaration a reusable base. Only concrete types can be instantiated. This flag applies to its own declaration and defaults to `false` on each child. |
| `State:` | Defines per-agent slots and their initializers. A child can replace an inherited initial value with one of the same type. New slots follow inherited slots. |
| `Rule name:` / `Override Rule name:` | Adds a rule or replaces an inherited one. Overrides keep the original position. New rules follow inherited ones. |

## Values and observations

| Form | Meaning |
| --- | --- |
| `1.5`, `.25`, `1e-3`, `-10 um`, `true` | Scalars, quantities, and Booleans. Parameter and state initializers infer their types and dimensions from their expressions. |
| `+`, `-`, `*`, `/`, comparisons, `Not`, `And`, `Or` | Arithmetic binds before comparisons, then `Not`, `And`, and `Or`. Parentheses group expressions. Boolean operations short-circuit left to right. |
| `Min(a, b)` | Takes the smaller of two numbers with compatible dimensions. |
| `Observe:` with `name = expression` | Defines a local binding for the current rule. Initializers and configuration use compile-time values. Observations can also read the current simulation context. |
| `Age`, `TimeStep`, `State(active)` | Agent age, step duration, and the acting agent's state value. |
| `Field(nutrient)`, `Gradient(nutrient)` | Local concentration and its world-coordinate gradient at the same sample location. Contained agents sample at the outermost host's position. |
| `Nearest(tumor, 10 um)` or `Nearest([tumor, stroma], 10 um)` | Optional nearest agent in the environment. Matches descendants of the selected types and breaks distance ties by lowest stable ID. A contained actor gets an absent handle. |
| `Contained(marker)` | Optional direct occupant of the actor, including descendants of the requested type. Picks the lowest matching stable ID. |
| `Inside()`, `Inside(host)` | Tests whether the actor is in a container, or whether the immediate container matches the requested type or a descendant. |
| `target exists` | Checks an optional agent handle. Guard a target action with `When target exists:` or a condition that establishes the handle is present. |

## Rules and actions

| Rule construct | When it acts |
| --- | --- |
| `Rule name:` | Reads the start-of-step snapshot. Ordinary actions form one atomic group per rule. |
| `When expression:` | Enables its body when the Boolean guard is true. |
| `Chance p:` | Proposes an independent atomic group with dimensionless probability `p` and one seeded draw. |
| `Rate r:` | Proposes an independent atomic group with probability `1 - exp(-r × TimeStep)`, where `r` is an inverse-time rate. |
| `On Creation:` | Runs once per creation event. Founders receive this event on the first step. A daughter receives it on the step following division. |
| `On Division:` | Runs on the retained parent on the step after division. |
| `On Release:` | Runs on the released agent on the step after it leaves its container. |

A lifecycle block replaces a rule's regular body. `Chance` and `Rate` can appear under `When` and cannot nest in each other. The engine resolves proposals by stable agent order, rule order, and group source position. The first enabled ordinary action determines the ordinary group's position. A rejected group discards all of its effects, including withdrawals and conflicting state writes. Removed agents' queued events are discarded. See the [engine phase order](../../docs/engine/world-transition.md#authored-rule-transactions).

| Action | Effect |
| --- | --- |
| `Set State(name) = value` | Updates the actor's slot with a compatible type and dimension. |
| `Take amount From field` | Withdraws up to the available amount at the local grid node. Add `Into State(store)` to credit exactly what was withdrawn. |
| `Release amount Of field` | Deposits a local amount into a field. |
| `Move distance Along direction` | Stages a nonnegative displacement along a normalized three-component vector. A zero direction produces no movement. Valid for free agents. |
| `Capture target` | Moves an existing agent into the actor's contents. |
| `Create type In Contents` | Creates a new agent of a concrete type inside the actor. |
| `Release target` | Moves a directly contained target into the actor's surroundings. |
| `Remove`, `Remove target` | Removes the actor or target and recursively removes its contents. |
| `Rupture` | Removes the actor and releases its direct contents in one atomic operation. |

The engine resolves each agent's native field exchange before its authored groups. Release into the world uses seeded placement and rejects the group if placement fails. Contained agents retain their IDs and can run rules, grow, and divide in their container.

## Growth and division

| Native cell syntax | Behavior |
| --- | --- |
| `Growth = 0.2 um3/min`, `DivideAt = 1.3 um` | Grows cell volume and enables at most one division per step at the configured diameter. |
| `Division:` | Optional `DaughterToParentRatio` and nonzero dimensionless `Axis`. The ratio is daughter volume divided by retained parent volume. Defaults are equal volume and a seeded axis. |
| `DivisionTransition:` | Requires `DivideAt` on the cell. `DaughterType` selects a concrete `CELL` with exactly one population and `Probability` controls the type-change trial at division. |
| `FieldRule nutrient:` | Sets optional `Consume`, `Secrete`, `ArrestBelow`, and `DieBelow`. Thresholds read the starting concentration. Death takes precedence over arrest. |
| `FieldHazard nutrient:` | Uses `Sensitivity` times the local concentration as a death rate. |
| `Chemotaxis:` | Uses `Field` and `MovementPerStep` to move up the named field's gradient. |
| `Interaction:` | Uses `TargetType` or `TargetTypes`, `Radius`, and `KillProbability` for local removal trials. An optional `ModulatedBy field:` block scales the base probability by `min(MaxMultiplier, 1 + Gain × concentration)` and clamps to one. |

Division conserves volume. The parent keeps its ID and age. The daughter gets a fresh ID, starts at age zero, and runs its first rules on the following step. Amount-valued state splits equally between parent and daughter independently of the volume ratio. Other inherited state is copied.

## Units and experiments

| Quantity | Example syntax |
| --- | --- |
| Length, positions, and bounds | `1000 nm`, `1 um`, `[0, 0, 0] um` |
| Time and inverse time | `500 ms`, `1 min`, `2 h`, `0.01 1/min` |
| Diffusivity and growth | `0.25 um2/min`, `0.2 um3/min`, `0.2 fL/min` |
| Concentration and gradient | `1 uM`, `1 nmol/L`, `1 uM/um` |
| Supply and exchange rates | `3 uM/min`, `0.06 fmol/min` for cell exchange |
| Amounts for `Take`, `Release`, and stores | `0.004 fmol`, `1 pmol` |
| Field hazard `Sensitivity` and modulation `Gain` | `1/(uM*min)`, `1/uM` |
| Counts, seeds, grid nodes, and step intervals | Integers such as `17` |
| Probabilities, ratios, and division-axis components | Dimensionless numbers such as `0.5` |

Units are case-sensitive. Both `u` and `µ` denote micro. An exponent applies to the scaled unit, so `nm2` means square nanometers. Use `*` for products and parentheses for a compound denominator. Compound units contain no spaces. `-10um` and `-10 um` are equivalent. A unit beginning with `1/` requires a space after the numeric value. A unit following a vector or bounds pair applies to each component. The loader converts compatible dimensions, such as `1000 nm` and `1 um`, before checking numerical ranges.

| Scope and syntax | Behavior |
| --- | --- |
| Experiment `Seed`, `TimeStep`, `Steps`, `SnapshotInterval` | Required. Set the random seed, physical duration of each step, transition count, and sampling interval in whole steps. |
| Experiment `Threads` | Optional CPU worker request. Omit it for automatic selection. |
| Experiment `SnapshotContacts = true` | Selects snapshot-based contact relaxation. Omission selects ordered relaxation when there is no spherical mechanics block. |
| Experiment `SphericalMechanics:` | Selects the bundled model-unit force law. Requires `MaxDisplacement` and accepts `InteractionMargin`. Incompatible with `SnapshotContacts = true`. |
| Condition `For nutrient:` | Sets `Initial` and, for `@FixedConcentration`, a prescribed `Boundary` concentration. |
| Field supply `In tissue:` or `In [left, right]:` | Sets local `Initial` and/or `Source`. Regional sources add in overlaps and the last applicable initialization wins. |
| Condition `SeedPopulation colony:` | Overrides `Center`, `Radius`, or both. |
| `CONDITION reduced EXTENDS supplied:` | Inherits one condition. Listed properties replace inherited values and omitted settings carry through. Conditions can refer forward. A root condition supplies every field. |

### Measurement selectors

| Form | What it samples |
| --- | --- |
| `Count colony In Environment` | Free agents in the named population, including offspring. A type name selects that type and its descendants. |
| `Count bacterium In tissue` | Free agents whose centers lie in the closed region. |
| `Count marker In Contents(host)` | Direct occupants of live containers of the requested type or its descendants. |
| `Count bacterium In Environment Where State(active)` | Applies a Boolean filter to each selected agent's completed state. |
| `Mean nutrient In tissue` | Equal-weight mean of the lattice nodes in the closed region. A region with no samples yields a missing value. |

## Implementation boundaries

| Design syntax in the grammar | Current runtime |
| --- | --- |
| `Cylinder` regions | Accepts `Box` and `Sphere`. |
| `Delivery`, `Schedule`, `Recruitment`, `Apply`, `Disable` | Uses authored founder placement and static field supplies. |
| `Repulsion`, `Attraction`, `Adherence` as physical coefficients | Uses the bundled model-unit preset with geometric overrides. |

See the [design proposals](../../docs/planning/future-ideas.md#proposed-lung-cancer-treatment-mechanisms) for planned capabilities. Validate executable source through the [CLI or Studio](../../docs/guides/soma-language.md#validate-and-run). The standalone path starts with declarations. The separate legacy header reader recognizes `language 1;`. For compiler internals, see the [source guide](src/README.md) and [Rustdoc conventions](../../docs/development/source-documentation.md).
