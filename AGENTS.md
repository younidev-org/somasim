# SomaSim source documentation

Follow the [extensive Rust documentation standard](docs/development/source-documentation.md) for new or changed code in important modules. When a maintainer asks to **document a file extensively**, apply the full standard to the named file, including private declarations and function bodies. Use the core engine sources as the reference.

Whenever you edit `crates/core/src/`, update the affected Rustdoc and inline explanations in the same change. Check callers and neighboring modules for comments that describe the old contract. Update the [world transition guide](docs/development/world-transition.md) when the change affects phase order, visibility, numerical behavior, or replay.

Format each Rustdoc parameter entry as ``/// - `name`: Description.``

## Soma source tokens

Define authored keywords, punctuation, operators, and unit spellings in [the shared syntax module](crates/language/src/syntax.rs). Use its constants from the lexer, parser, lowering, and diagnostics. Update the EBNF and relevant fixtures when changing a token's spelling.

## BioDynaMo reference

Use the pinned BioDynaMo CPU implementation as the reference for SomaSim engine design and changes, including cell definitions, behavior composition, and inheritance. Consult the relevant upstream subsystem through the [BioDynaMo porting guide](docs/research/biodynamo.md). Document which upstream semantics SomaSim adopts, where it differs and why, and how the implementation is verified. For mechanisms without an upstream equivalent, document the scientific model and how it fits the engine's observation, effect, and commit phases.

## Diagnostics

For checked engine failures, use `ensure!(condition, DiagnosticCode::Variant.error(format_args!(...)))`. Keep stable identifiers in `crates/core/src/diagnostic.rs`, and put the failing value, units, and declaration path or slot in the message at the check site. Render failures as `[ERROR] [CODE] message`. Reserve `[WARN] [CODE] message` for recoverable diagnostics when a caller can continue. Return errors through the caller so each failure is rendered once.
