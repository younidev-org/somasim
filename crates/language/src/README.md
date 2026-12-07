# Soma language source

Read this folder in source-to-model order. Start at `lib.rs` for the standalone and historical entry points, then follow `lexer.rs`, `parser.rs`, and `ast.rs` to trace how authored text becomes a tree. The tree is the handoff to [lowering](lowering/README.md).

When changing a spelling, update `syntax.rs` and `grammar.ebnf` together. Syntax recognition and supported execution can move at different speeds. A construct may have an agreed grammar before lowering can provide the engine inputs it needs.

When investigating a diagnostic, trace its byte span back toward the lexer. Primary and related locations use the original UTF-8 buffer of the project's one model document. `diagnostics.rs` owns presentation. `quantity.rs` converts literals for fixed settings, and `lowering/expression.rs` compiles typed expressions and compound units. The shared validator decides whether physically well-typed inputs are valid for the model.

`parse_model_with_diagnostics` returns all structural parser errors in source order and skips lowering when the tree is incomplete. The older standalone entry points expose the first diagnostic for callers that accept a single error.

Use the integration tests in `../tests/parse.rs` to check the public source boundary. Use the runtime integration tests to run authored Soma and verify its scientific artifacts.

## Studio token catalog

Studio reads `editor-tokens.json` for completion and hover help. After changing
token spellings or descriptions in `syntax.rs`, regenerate the catalog from the
repository root. The language tests check that it matches the Rust vocabulary.

```sh
cargo run --locked --quiet -p somasim-language --example editor-tokens > crates/language/src/editor-tokens.json
```
