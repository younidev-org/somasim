# Soma source language v1

Every source document begins with `language 1;`. This is the source language version, independent of the application, project, and results versions. `read_version` checks the header before the declaration body and returns the first body byte. An unsupported version reports its spelling and byte range and directs the author to a compatible build or a converter. Version numbers are unsigned decimal integers without leading zeroes.

- [Grammar](src/grammar.ebnf)
- [Founder division example](examples/founder.soma)
- [Coupled fields and behaviors example](examples/coupled.soma)

## Source map

| When changing | Start here |
| --- | --- |
| Version recognition or where a body parser should start | [Header reader](src/lib.rs) |
| Header error categories, source spans, or recovery messages | [Diagnostics](src/diagnostics.rs) |
| The declared v1 syntax | [Grammar](src/grammar.ebnf) |
| Public checks for header acceptance, rejection, and source locations | [Integration tests](tests/parse.rs) |

The [lexer](src/lexer.rs), [parser](src/parser.rs), [syntax tree](src/ast.rs), and [lowering](src/lowering.rs) files describe their planned boundaries. Follow the [source documentation standard](../../docs/development/source-documentation.md) when adding language code. For this crate, cover accepted inputs, byte spans, units, and compatibility.

## Source and declarations

Source is UTF-8. ASCII whitespace and `#` comments ending at a line break or end of file may appear between tokens. Separate a quantity from its unit with whitespace or a comment. A vector or pair has a single unit after the closing bracket when its property is dimensional. A number may include a sign, decimal fraction, and scientific exponent. Bounds must resolve to integer micrometers. Counts and step settings are unsigned integers. Numeric values must be finite and fit the type and range of the shared model.

Names contain 1–64 ASCII letters, digits, underscores, or hyphens. Interpret bare tokens in their grammatical context, so `123` can be a name in a name position. Names are case-sensitive and scoped by declaration kind. Forward references are allowed. Keywords are recognized in their grammatical positions. For example, `field oxygen` declares a field inside `environment` and configures a declared field inside `condition`.

Use one environment, one experiment, and at least one named field, cell type, population, and condition. Conditions supply each declared field exactly once. Preserve declaration order for populations, fields and ordered rules, including field responses and regional supplies. A property or singleton block may appear at most once in its owning block. Named declarations must have unique names in their namespace. Blocks and properties can otherwise appear in any order.

## Required and optional settings

| Block | Required entries | Optional or repeated entries |
| --- | --- | --- |
| `environment` | `bounds`, one or more `field` declarations | Named `region` declarations |
| Field declaration | `resolution`, `diffusion`, `decay` | `boundary` defaults to `fixed_concentration`. The other policy is `zero_flux`. |
| Box / sphere region | Box uses `min` and `max`. Sphere uses `center` and `radius`. | |
| `cell` | `diameter` | `movement` and `growth` default to zero. `divide_at` enables division. Optional typed blocks are listed below. |
| `population` | `cell_type`, `count`, `center`, `radius` | `region` constrains founder placement. |
| `experiment` | `seed`, `threads`, `time_step`, `steps`, `snapshot_interval`, `capabilities` | `spherical_mechanics`. Omission selects positional relaxation. |
| `spherical_mechanics` | `adherence`, `max_displacement` | `preset` defaults to `biodynamo-sphere-v1`. `interaction_margin`, `repulsion`, and `attraction` override its coefficients. |
| Condition field supply | `initial`, plus `boundary` for a fixed-concentration field | Named `region` supplies. Omit `boundary` for zero flux. |
| Regional supply | | `initial` overrides the starting value, and `source` adds concentration over time. Each region may be supplied at most once per field in a condition. The last applicable initial override wins and source rates add where regions overlap. |

### Typed cell behaviors

| Cell entry | Contract |
| --- | --- |
| `movement` | Isotropic displacement limit in length per step. |
| `growth` | Volume gained per minute before the configured size cap. |
| `divide_at`, `division` | `divide_at` sets the diameter threshold. The optional `division` block requires it and supplies a `daughter_to_parent_ratio` and an optional dimensionless `axis`. The default is the seeded equal split. |
| `chemotaxis` | Requires a `field` reference and a directed `movement` distance per step. |
| `interaction` | Requires a `target_type` cell reference, a `radius`, and a dimensionless per-neighbor, per-step `kill_probability`. |
| `field_rule` | One optional block per referenced field. `consume` and `secrete` each take a concentration rate or an amount rate. Optional `arrest_below` and `die_below` take concentrations. |

Physical values use canonical engine units in the grammar, including `um` for length, `uM` for concentration, `fmol/min` for amount exchange, and `force` for the spherical solver's model force unit. The supported `µm` and `µM` spellings are aliases. Movement and displacement caps are per step. Growth, diffusion, decay, and exchange are specified per minute or with the corresponding rate units. Counts, IDs, ratios, probabilities, and axis components carry no units.

Capabilities use the existing engine names. All experiments declare `mechanics` and `diffusion`. Include `movement`, `growth`, `division`, `field_response`, `local_interactions`, and `death` as required by the enabled rules. References, limits, stability, and behavior timing follow the [shared model guide](../../docs/model.md) and [world transition contract](../../docs/development/world-transition.md).

## Extending the language

The version header is the dispatch point for future grammars. Within v1, existing declarations retain their meaning and order. A new mechanism can add a typed block with its own properties and units. Lower it into the shared model and validate it there before the engine runs it. That keeps source syntax out of the numerical kernels and allows future project imports, libraries, and execution modes to share the same model boundary.

This slice implements the header reader. Body parsing, property validation, lowering, and CLI and Studio integration are tracked in the [v0.5 milestones](../../docs/MVP_CHECKLIST.md#v050--versioned-language-and-model-lowering).
