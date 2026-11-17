# Soma syntax contract

The [EBNF](src/grammar.ebnf) defines the agreed source syntax for implementation.
The examples use this contract. The parser, lowering, and general agent rule
engine still need implementation. The existing Rust header reader accepts the
earlier `language 1;` form. The agreed source syntax begins with declarations,
and its version will need to be recorded by the project and runtime.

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
Names are case-sensitive. Hyphens inside names are part of the identifier,
so subtraction between names must be spaced. Forward references are allowed.
Duplicate declarations in the same namespace and ambiguous references fail
validation.

`AGENT` is the common agent declaration. `CELL` adds native cell mechanisms.
Each declaration can use one `EXTENDS parent`. A parent must be a compatible
agent type, and inheritance cycles are invalid. Further native biological
categories need their own defined properties before being exposed.

`POPULATION particles OF virus:` identifies the type instantiated by a named
population. The same type can have several populations. `Region` on a
population constrains initial placement. Full founder spheres must fit in that
region. Regions do not constrain later movement.

## Values and observations

Numbers may use decimals and scientific exponents. Types and units are inferred
from parameter and state initializers, then checked at every use. Parameters
are fixed for a run. Each agent has its own declared `State`.

`Field(oxygen)` samples the local concentration. `State(infected)` reads the
acting agent's state. `Observe` optionally binds rule-local observations.
`Nearest(type, distance)` returns an optional target, with stable-ID tie
breaking. A list of types may replace one type. `FirstContained(type)`
selects a direct contained agent by stable ID. Existence must be checked before
using a potentially absent target.

Built-in values carry `@`, including `@FixedConcentration` and `@ZeroFlux`.
Shape constructors use `Region tissue = Box:` or `Region site = Sphere:`.
`FieldRule oxygen:` configures a cell's exchange and thresholds.
`For oxygen:` configures a declared field in a condition, and `In tissue:`
references an existing region for a local initial value or source.

Logical words are `Not`, `And`, and `Or`. Parentheses group expressions.
Arithmetic binds before comparisons, followed by `Not`, `And`, and `Or`.
Logical evaluation short-circuits left to right. `Min(a, b)` requires
compatible numeric dimensions.

## Rules and actions

Rules observe the start-of-step snapshot and stage actions. Rules are evaluated
in stable agent and declaration order. Each eligible rule produces an atomic
action group. A `Chance probability:` block gates actions with one seeded
draw. A `Rate r:` block uses probability `1 - exp(-r × TimeStep)`, with
`r` in inverse time. Multiple stochastic blocks in one rule require defined
draw ordering and group success semantics before execution is supported.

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

Action acceptance, release placement, containment observation, and state
inheritance are engine contracts. The syntax does not make those mechanisms
executable by itself. Conflicting writes require defined precedence or
aggregation before a model can run.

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

Division conserves the predivision volume. Daughters start executing biological
rules on the following step. User-defined state splitting and native age
inheritance still need an engine policy and acceptance cases.

## Units and experiments

Use `um`, `uM`, `min`, `fmol`, and `nN`, with `µm` and `µM`
aliases. Rates use denominator notation, including `um3/min`, `1/min`,
`1/uM`, and `1/(uM*min)`. The star denotes multiplication in a denominator.
The slash also denotes arithmetic division between expressions, such as
`total / count`. The lexer recognizes the listed unit spellings after a
number. Semantic validation checks dimensional consistency.

nN mechanics requires a physical mobility or drag law. The current core's
model-force coefficients cannot be relabeled as nN. The implementation must
resolve physical scaling and record its settings before these inputs can run.

Experiments define seed, timestep, step count, snapshot cadence, and execution
settings. Required engine capabilities and the mechanics preset are resolved
internally. Conditions provide field supplies, treatment schedule applications,
seed overrides, and disabled recruitment. Schedules, delivery, and recruitment
follow the semantics in the language development guide.

Measurements use `Count type In Environment`,
`Count type In Contents(container_type)`, or `Mean field In region`.
`Where expression` filters counted agents using their own state. Type counts
include descendants. A population name can select its members, including their
offspring. A measurement must resolve its subject unambiguously and distinguish
contained from environmental agents.

## Implementation boundaries

`lexer.rs`, `parser.rs`, `ast.rs`, and `lowering.rs` define the planned
source-to-model layers. `lib.rs` and `diagnostics.rs` currently implement
the earlier header contract. Follow the repository's
[source documentation standard](../../docs/development/source-documentation.md)
and keep parsing, filesystem access, and export formats outside the core.
