# Extensive Rust source documentation

**“Document a file extensively” means applying this standard to the whole file.** Cover module and type declarations, every field and variant, public and private functions, and the code inside each function. The [world module](../../crates/core/src/state/world.rs) demonstrates the expected depth and spacing. The [scheduler](../../crates/core/src/scheduler.rs) demonstrates how to explain a numerical phase and its mutation order.

## Where it applies

Use this standard for new or changed code that defines simulation behavior, numerical methods, model or language semantics, or persistent data contracts.

| Important module | Decisions to document |
| --- | --- |
| Core state, scheduler, behavior, and environment | Identity, phase visibility, units, numerical limits, boundary handling, and seeded draw order |
| Model, validator, language, and project loading | Accepted inputs, source spans, units, reference resolution, defaults, and compatibility |
| Runtime supervision, result storage, and scientific export | Ownership, cancellation, failure behavior, format versions, and time and coordinate conventions |
| CLI and Studio integration boundaries | Input assumptions, shared service contracts, and how errors or state changes reach the user |

For routine changes, apply the standard to the declarations and bodies you add or touch. An explicit request to document a file extensively covers the entire named file, even outside these modules. In tests and benchmarks within scope, explain why the fixture is shaped that way, what the assertions protect, and what setup falls outside the measurement.

## Required coverage

1. **Module and declarations.** Open with `//!` explaining the module’s responsibility and how it fits into the pipeline. Use `///` on types, every struct field and enum variant, constants, and public re-exports. Explain units, valid states, ownership, index meaning, and lifetime where relevant. Use ordinary comments for imports, derives, attributes, private module declarations, and `impl` blocks to explain their role.
2. **Functions and methods.** Give every public or private function at least one Rustdoc paragraph explaining what it does, when to call it, and the assumptions that matter. Add JavaDoc-style sections using Rustdoc headings. List each parameter by its signature name in order, including `self`, and describe its units, bounds, ordering, ownership, and mutation where relevant. Omit `# Parameters` for functions with no parameters. Use `# Returns` for the result or in-place effect, and add `# Errors`, `# Panics`, or `# Safety` where applicable.
3. **Function bodies.** Annotate every executable statement and meaningful continuation line, including branches, chained calls, struct initializers, and return expressions. Explain the reason for the operation, the invariant it protects, or what would change if it moved. Blank lines and punctuation-only lines need no comment. For numerical code, explain the formula, units, boundary cases, and any operation order that affects replay. For state changes, explain what gets committed and when other phases can observe it.

## Rustdoc spacing

Write each parameter entry as ``/// - `name`: Description.``

Use one blank `///` line between the opening paragraph and the first heading, and between sections. Start section content on the line immediately after its heading. Indent wrapped parameter descriptions by two spaces after `///`.

```rust,ignore
/// Advance the world by one step. Publish the next index after the scheduler
/// succeeds so callers can read the cells and fields at the same time boundary.
///
/// # Parameters
/// - `self`: Mutable world containing the colony, fields, and random stream.
///
/// # Returns
/// Success once the new state and step index are visible together.
///
/// # Errors
/// Returns an error if the index overflows or the scheduler rejects the step.
```

Check parameter names against the signature and verify that comments match the implementation. Run formatting and build Rustdoc with private items enabled for the affected crate. For a documentation-only pass, review the diff to confirm the executable code is unchanged.
