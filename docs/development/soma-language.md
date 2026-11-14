# The .soma language · v0.5 implementation specification

A `.soma` document describes a biological experiment. It defines the cell types, populations, environment, and conditions that the Rust engine will simulate. The author chooses and configures supported mechanisms. The engine owns their equations, observation timing, and effect order. The first milestone ends when a founder division model and a coupled signaling model run through the shared runtime with the same scientific results as their YAML equivalents. [MVP checklist](../MVP_CHECKLIST.md#v050--versioned-language-and-model-lowering)

## What authors can express

| Declaration | Required coverage by the end of v0.5 |
| --- | --- |
| `environment` | Cubic bounds, named scalar fields, box and sphere regions, field resolution, diffusion, decay, fixed concentration and zero flux |
| `cell` | Initial geometry, movement, growth, division threshold and optional ratio and axis, field uptake and secretion, arrest and death thresholds, local attacks, and chemotaxis |
| `population` | Reference to a cell type, founder count, seed center and radius, and optional seed region |
| `experiment` | Seed, time step, steps, snapshot cadence, thread count, supported capability declarations, and optional spherical mechanics preset and overrides |
| `condition` | Initial concentrations, fixed face concentrations where required, and named regional initialization and sources |

Use the [model guide](../model.md) for the accepted parameters and units. Use the [world transition guide](world-transition.md) for behavior and effect semantics, and the [pinned BioDynaMo comparison](../research/biodynamo.md) for the upstream reference. New cell and field names are model data. A named macrophage can combine supported behaviors now. A mechanism such as engulfment requires its own observation, state, effects, and verification before the language exposes it.

## Proposed version 1 syntax

Use explicit braces and property terminators so the parser can recover at recognizable boundaries. A single runnable input has one version header, one environment, one experiment, and at least one condition. Cell types, populations, fields, regions, and conditions have names in separate namespaces. Allow forward references and check them after collecting declarations. Preserve source order when lowering ordered declarations and rules because changing that order can change seeded results.

The following example illustrates the founder division slice. The syntax is proposed for implementation.

```soma
language 1;

environment {
  bounds = [-80, 80] um;
  field oxygen {
    resolution = 5;
    diffusion = 0 um^2/min;
    decay = 0 1/min;
    boundary = fixed_concentration;
  }
}

cell founder {
  diameter = 8 um;
  growth = 16 um^3/min;
  divide_at = 10 um;
}

population colony {
  cell_type = founder;
  count = 1;
  center = [0, 0, 0] um;
  radius = 0 um;
}

experiment {
  seed = 42;
  threads = 1;
  time_step = 1 min;
  steps = 120;
  snapshot_interval = 2;
  capabilities = [mechanics, growth, division, diffusion];
}

condition standard {
  field oxygen {
    initial = 40 uM;
    boundary = 40 uM;
  }
}
```

Use `#` for line comments. Use the current model ID rules for names and UTF-8 for the source, including comments and unit aliases such as `µm` and `µM`. Recognize negative coordinates and decimal and scientific notation. Parse a numeric literal and its optional unit separately. Resolve units against the property's expected dimension during lowering. For example, length in `um`, volume rate in `um^3/min`, and concentration in `uM` remain distinct even when their numeric values match. Require explicit units for physical quantities and keep counts, flags, and ratios dimensionless. Keep per-step displacement distinct from rates per minute. Reject unsupported units and conversions that yield nonfinite values.

Use `grammar.ebnf` for the syntax contract and a property table for allowed keys, multiplicity, required values, and dimensions. Report duplicate properties, unknown keys, duplicate names, and missing required declarations at their source locations. Reject an unsupported language version before interpreting its declaration bodies. Version the language independently of the application, project manifest, and saved results.

## Build order and ownership

1. **Define the grammar and first fixture.** Write the exact productions for the version header, declarations, nested blocks, and typed values. Write the founder fixture and a small malformed example alongside the grammar. Map the explicit field supply to the shared model. Where the YAML fixture uses legacy oxygen storage, verify whether the equivalent fixture needs a compatibility mapping to preserve the legacy artifact layout.
2. **Implement the lexer and AST.** In `lexer.rs`, tokenize UTF-8 source and attach a source ID and half-open byte range to every token. In `ast.rs`, retain the spans of names, references, values, and units so errors can point to the relevant part of a declaration. Keep the parser independent of the filesystem and engine.
3. **Implement the parser and diagnostics.** In `parser.rs`, use recursive descent for blocks and values. Recover at statement terminators, closing braces, and top-level declarations. Always consume input or stop on error. Return recoverable syntax diagnostics for incomplete editor input and require a clean result for execution. Store severity, stable code, message, primary span, optional related spans, and a recovery hint in `diagnostics.rs`. Render terminal diagnostics through Miette at the CLI boundary. Convert byte spans to the editor’s line and UTF-16 column coordinates at the Studio boundary. Keep source IDs and spans intact when the later project loader supplies multiple files.
4. **Lower to the shared model.** In `lowering.rs`, check declaration shape and units, then build `somasim_model::Model` directly. Keep a map from model properties back to source spans, including reference use sites and their declarations. Share the existing validator for references, geometry, capability combinations, limits, and solver stability. Give semantic diagnostics a structured property path where necessary for span mapping. The validator and engine remain independent of `.soma` syntax.
5. **Connect the runtime and broaden coverage.** Activate the `language` crate in the workspace when it has a buildable slice. The current runtime preparation and execution paths read archived YAML. Add a format-aware input path that archives the original `.soma` source and language version, loads it for execution, and shares typed-model validation, live-cell budget checks, and simulation with YAML. Keep existing saved YAML runs readable. After founder division passes, cover two-field signaling, multiple populations, regions, mechanics, and the remaining supported behaviors.

The interface between layers is **source → tokens → spanned AST → shared Model → validated model → runtime → engine and saved results**. Keep biological rule lowering and editor diagnostics outside `crates/core`. Follow the [source documentation standard](source-documentation.md) for the public and private Rust interfaces.

## Acceptance criteria

- Run the founder division and coupled signaling fixtures through the release CLI in both formats. Compare effective settings, sample times, stable IDs, cell state, population counts, field values, and VTK data. Compare scientific content when metadata identifies the source format or an export layout differs. Use byte comparison when the formats emit the same artifacts.
- With two named fields and two populations, rename a declaration and update every reference. Verify that the same rules and trajectories are recovered, with labels and corresponding export names reflecting the rename.
- Verify diagnostics for an unknown language version, duplicate name, unknown reference, incompatible unit, unstable timestep, malformed Unicode-adjacent input, and an unfinished block. Check the primary span and any related declaration span. Exercise source IDs across multiple buffers at the diagnostic boundary.
- Verify that invalid input leaves no simulation output and that an archived valid run reopens through the shared result reader. Run formatting, private-item Rustdoc, workspace Nextest, and the frozen YAML release checks. Use pnpm when the Studio adapter is wired. [Verification commands](../verification.md)

## Extension points

Portable manifests, imports, and bundled libraries belong to v0.6. When type inheritance is added, resolve a hierarchy such as `Cell → ImmuneCell → Macrophage` before engine construction. Specify cycle detection, override precedence, and whether targeting can include descendants. An inherited definition and an equivalent explicit definition should produce the same resolved rules and seeded results. Keep this type-level reuse separate from the division rules that determine what a daughter inherits during a run.
