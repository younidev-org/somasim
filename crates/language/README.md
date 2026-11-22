# Soma syntax contract

The [EBNF](src/grammar.ebnf) defines the agreed source syntax for implementation.
Each project keeps its model declarations in one `.soma` document.
The CLI runs the standalone subset beginning with declarations, as shown
by [founder division](examples/founder.soma) and the
[coupled execution fixture](../../tests/fixtures/language/coupled.soma).
Run metadata records the language version. The standalone path also accepts
typed parameters, agent definitions, and authored rules. See the
[execution guide](../../docs/development/soma-language.md#run-the-standalone-slice).

- [Tissue repair feature case](examples/tissue-repair.soma)
- [Founder division](examples/founder.soma)
- [Coupled signaling](examples/coupled.soma)
- [General biology](examples/general-biology-design.soma)
- [HIV agents](examples/hiv-infection-design.soma)
- [Lung cancer treatment](examples/lung-cancer-treatment.soma)
- [Andrea example](examples/andrea.soma)
- [Tumor microenvironment](examples/tumor-microenvironment.soma)
- [Mechanism semantics and engine work](../../docs/development/soma-language.md)

## Layout and names

Source is UTF-8. Blocks use a colon, newline, and indented body. Use spaces
consistently. Blank lines and `#` comments do not affect indentation. Bracketed
lists may span lines with commas between elements and no trailing comma.
A final newline may be implicit at EOF.

Top-level keywords are uppercase. Properties, rule constructs, and native
queries use PascalCase. User-defined names start with a lowercase ASCII letter
and contain up to 64 lowercase letters, digits, underscores, or hyphens.
Names are case-sensitive. Reserved words such as `true`, `false`, and `exists`
match whole tokens. `growth-rate` is one name. Use spaces on both sides of
binary minus, as in `growth - rate`. Forward references are allowed.
Model-level declaration names are unique across kinds. A field, region, cell
type, population, or condition reserves its lowercase name for the entire model.
For example, `POPULATION tumor_cells OF tumor` declares `tumor_cells` and refers
to the existing `CELL tumor`. Reusing a declared name is an error that points to
both declarations. References can appear wherever their declaration kind is
accepted.

`AGENT` is the common agent declaration. `CELL` adds native cell mechanisms.
Use cell declarations for growth, division, chemotaxis, field response, and
interaction settings. Both declarations accept state and rules.
Each declaration can use one `EXTENDS parent`. An `AGENT` can extend an
`AGENT`. A `CELL` can extend either kind. Inheritance cycles are invalid.
Children inherit native properties, state, and rules. An assignment in the
child replaces the inherited property or supplies a new default for the same
state type. Use `Override Rule name:` to replace an inherited rule in its
existing position. New state slots and rules follow inherited ones in
declaration order. `Abstract` applies only to its own declaration and
defaults to `false`. Populations, creation actions, and division transitions
instantiate concrete types.

`POPULATION particles OF virus:` identifies the type instantiated by a named
population. The same type can have several populations. `Region` on a
population constrains initial placement. Full founder spheres must fit in that
region. Regions do not constrain later movement.

## Values and observations

Numbers may use decimals and scientific exponents. Types and units are inferred
from parameter and state initializers, then checked at every use. Parameters
are fixed for a run. Each agent has its own declared `State`.

Configuration expressions and initializers can use literals, other
compile-time parameters, and pure operations. Parameter references may point
forward. Reject cycles. Resolve and check these values before seeding,
including condition overrides. `Age`, `TimeStep`, `State(...)`,
`Field(...)`, and agent queries require a simulation context. They are
available where applicable in rules and agent measurement filters.

`Field(oxygen)` samples the local concentration. `State(infected)` reads the
acting agent's state. `Observe` optionally binds rule-local observations.
`Nearest(type, distance)` returns an optional target among agents in the
environment, with stable-ID tie breaking. A list of types may replace one
type. Both `Nearest` and `Contained` include descendants of named types.
`Contained(type)` selects the direct contained agent with the lowest stable
ID. Before using a target in an action, guard its observation with
`When target exists:` or a Boolean condition that implies its existence.
`Inside()` is true when the acting agent has a container.
`Inside(type)` checks whether its immediate container matches the named
type or a descendant. `Gradient(field)` returns the local concentration
gradient as a vector in world coordinates. It uses the same environmental
sample location as `Field(field)`.

Built-in values carry `@`, including `@FixedConcentration` and `@ZeroFlux`.
Shape constructors include `Region tissue = Box:`, `Region site = Sphere:`,
and `Region vessel = Cylinder:`. A cylinder requires distinct `Start` and
`End` points on its axis and a positive `Radius`. Its ends are flat, and its
surface and end caps are included in region membership. The cylinder must
fit inside the domain.
`FieldRule oxygen:` configures a cell's exchange and thresholds.
`For oxygen:` configures a declared field in a condition, and `In tissue:`
references an existing region for a local initial value or source.

Logical words are `Not`, `And`, and `Or`. Parentheses group expressions.
Arithmetic binds before comparisons, followed by `Not`, `And`, and `Or`.
Logical evaluation short-circuits left to right. `Min(a, b)` requires
compatible numeric dimensions.

## Rules and actions

Rules observe the start-of-step snapshot and stage actions. Resolve proposals
in stable agent and rule declaration order. Each `Chance probability:` or
`Rate r:` block is an independent atomic action group with one seeded draw.
`Rate` uses probability `1 - exp(-r × TimeStep)`, with `r` in inverse time.
Stochastic blocks may appear inside `When` and cannot nest inside one another.
Actions outside them form one atomic group per rule. Within each rule, order
groups by source position, using the first enabled ordinary action as the
position of the ordinary group. Preserve source order within each group.
Evaluate guards and probability expressions against the same starting snapshot.
A proposal fails as a whole if any required action cannot be accepted.

A rule can use one lifecycle block in place of its regular body.
`On Division:` runs for the retained parent, `On Creation:` for the
new agent, and `On Release:` for an agent released by `Release` or
`Rupture`. These rules run once per committed event on the next step and
observe that step's starting snapshot. Founders receive a creation event
for the first step. Events for removed recipients are discarded. A division
can therefore trigger a division rule on the parent and a creation rule on
the daughter.

Reject conflicting writes to the same state field unless the model declares
precedence or aggregation. The spelling for such policies remains to be defined.

`Set State(name) = value` changes the acting agent's state.
`Take amount From field` consumes a local amount. An optional
`Into State(store)` tracks the amount actually consumed.
`Release amount Of field` adds a local field amount.
`Capture target` transfers an agent into the actor's contents.
`Release target` returns a contained agent to its surroundings.
`Create type In Contents` creates a new contained agent.
`Remove` deletes the actor and its nested contents, and
`Remove target` applies the same action to a selected agent.
`Rupture` releases direct contents and removes the actor atomically.
`Move distance Along direction` proposes one displacement for the current
step. The distance is nonnegative, and the direction is a three-component
vector normalized before use. A zero vector produces no movement. Accepted
displacements add to other active movement before mechanical forces and
confinement. Contained agents require internal geometry to use this action.

Built-in behaviors and authored rules read the same starting snapshot.
Resolve withdrawals in stable agent order, with each agent's built-in field
exchange before its authored action groups. Withdrawals receive at most the
remaining local amount. An accepted `Remove` or `Rupture` cancels pending
movement, growth, and division for the removed agent. See the
[proposed phase order](../../docs/development/soma-language.md#authored-agent-rule-execution).

A contained agent keeps its identity and can evaluate rules, grow, and divide.
Its daughters enter the same container. It observes the outermost container's
environmental field location. Internal spatial movement requires a future
internal geometry model. On release, use seeded placement near the former
container and enforce the surrounding space's boundary rules. The placement
algorithm and handling of insufficient space need a precise engine contract.

## Growth and division

`Growth` is a volume rate. `DivideAt` is the diameter threshold that enables
automatic division after growth. Each cell can divide at most once per step.
`Division` optionally specifies `DaughterToParentRatio` and `Axis`.
Omission selects equal splitting and a seeded direction. A specified ratio is
new daughter volume divided by retained parent volume. An axis is a nonzero
dimensionless vector normalized during lowering.

`DivisionTransition` requires `DivideAt`, `DaughterType`, and
`Probability`. At a successful division it makes one trial for changing the
new daughter's type. The retained parent keeps its type and ID. Population
assignment must be resolved unambiguously before execution. The lung example
supplies one population of the resistant target type.

Division conserves the predivision volume. The parent retains its identity and
age. The daughter receives a fresh ID, starts at age zero, and first executes
biological rules on the following step. User-defined state whose type is an amount of substance is split equally:
the parent and daughter each receive half of its predivision value, independently
of the cell volume ratio. Boolean, dimensionless, and other state values are
copied. Amounts must be nonnegative. This default treats amount-valued state as
an intracellular store; reference amounts belong in parameters. The engine
must validate and record these semantics before execution.

## Units and experiments

Units are case-sensitive. Apply a single SI prefix to meters (`m`),
liters (`L`), molar (`M`), moles (`mol`), newtons (`N`), or seconds (`s`).
Both `u` and `µ` denote micro. Minutes (`min`), hours (`h`), and days
(`d`) are also available.

| Where the value is used | Required dimension | Example units |
| --- | --- | --- |
| `Bounds`, region corners, centers, endpoints and radii, population centers and radii, `Diameter`, `DivideAt`, `MovementPerStep`, interaction radius, `Nearest` range, `Move` distance, `InteractionMargin`, `MaxDisplacement` | Length | `pm`, `nm`, `um`, `mm`, `m`, `km` |
| `TimeStep`, `Age`, schedule `Start`, `Duration`, and `RepeatEvery`, recruitment `Start`, `End`, and `Interval` | Time | `ms`, `s`, `min`, `h`, `d` |
| `Diffusion` | Area per time | `nm2/s`, `um2/min` |
| `Growth` | Volume per time | `um3/min`, `fL/min` |
| `Decay`, `Rate` | Inverse time | `1/s`, `1/min`, `1/h` |
| Field `Initial`, prescribed `Boundary`, `ArrestBelow`, `DieBelow`, `Field(...)`, and field `Mean` | Concentration | `nM`, `uM`, `mM`, `nmol/L` |
| Each component of `Gradient(...)` | Concentration per length | `nM/nm`, `uM/um` |
| Regional `Source`, schedule `TotalRate` | Concentration per time | `nM/s`, `uM/min`, `umol/(L*min)` |
| `Consume`, `Secrete` | Concentration per time or amount per time | `nM/min`, `fmol/min`, `pmol/h` |
| `Take amount From field`, `Release amount Of field`, and an amount store receiving uptake | Amount of substance | `fmol`, `pmol`, `nmol` |
| `Sensitivity` | Inverse concentration and inverse time | `1/(nM*s)`, `1/(uM*min)` |
| Modulation `Gain` | Inverse concentration | `1/nM`, `1/uM` |
| `Adherence` | Force | `pN`, `nN`, `uN`, `N` |
| `Repulsion`, `Attraction` | Force per length | `pN/nm`, `nN/um`, `N/m` |
| `Resolution`, `Count`, `Seed`, `Threads`, `Steps`, `SnapshotInterval`, `Repetitions` | Dimensionless integer | `4` without a unit |
| `Axis` components, `DaughterToParentRatio`, `Probability`, `KillProbability`, `MaxMultiplier`, `Weight`, `Chance` | Dimensionless number | `0.2` without a unit |

A positive integer suffix raises the scaled unit to that power. For example,
`nm2` means square nanometers. Use `*` for a product and `/` for a
denominator. Group a denominator with multiple factors, as in `1/(nM*s)`.
Other examples include `1/min`, `1/uM`, and `pmol/h`.
The slash also denotes arithmetic division between expressions, such as
`total / count`. Both `-10 um` and `-10um` mean negative ten micrometers.
In `-10 um - -10um`, the middle minus is subtraction. Leading signs are unary
operators, while exponent signs belong to the number, as in `1e-3`.
Match the longest complete unit after a number. Compound unit symbols have
no internal spaces. Units starting with `1`
require a space after the number, as in `0.01 1/min`. Semantic validation
checks the expected dimension at each use. Lowering converts compatible values
to the engine's units before applying range and precision checks. For example,
`Diameter = 1000 nm` and `Diameter = 1 um` resolve to the same length, and
`Diameter = 1 nN` is a dimension error.

`1 L` is `0.001 m3` and `1 M` is `1 mol/L`. Unit conversion treats
`1 fL` as `1 um3` and `1 nmol/L` as `1 nM`. A length unit written after
a bounds pair or position vector applies to every component. Parameters and
state infer their dimensions from initializers. Assignments and comparisons
require compatible dimensions, and `When` and `Where` require Boolean values.

Mechanics in newtons requires a physical mobility or drag law. The current core's
model-force coefficients need physical calibration. The implementation must
resolve physical scaling and record its settings before these inputs can run.

Experiments define seed, timestep, step count, snapshot cadence, and execution
settings. Required engine capabilities and the mechanics preset are resolved
internally. Conditions provide field supplies, treatment schedule applications,
seed overrides, and disabled recruitment. A seed override changes only its
listed properties. Schedules, delivery, and recruitment
follow the semantics in the language development guide.

Models can declare measurements. Runs record every declaration in source order,
and Studio can select which series to combine in charts. Measurements use `Count type In Environment`,
`Count type In Contents(container_type)`, `Count type In region`, or
`Mean field In region`. A regional count includes environmental agents
whose centers lie in the named region at measurement time.
`Mean` requires a field and a named region. `Where expression` filters
only counted agents using their own state. Type counts
include descendants. A population name can select its members, including their
offspring. A measurement must resolve its subject unambiguously and distinguish
contained from environmental agents. `Contents(type)` counts direct contents.
Recursive contents require a separate explicit form.

## Implementation boundaries

The [source guide](src/README.md) describes how the crate's modules fit together.

`lexer.rs`, `parser.rs`, `ast.rs`, and `lowering.rs` implement the standalone
source-to-model path. `quantity.rs` normalizes supported literal dimensions.
`syntax.rs` owns the token spellings used by these modules. Keep its constants
in sync with the EBNF when changing Soma syntax.
`diagnostics.rs` keeps byte spans for callers to render. The separate legacy
header reader still accepts the earlier `language 1;` form. Follow the repository's
[source documentation standard](../../docs/development/source-documentation.md)
and keep parsing, filesystem access, and export formats outside the core.
