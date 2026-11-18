# Soma language source

Read this folder in source-to-model order. Start at `lib.rs` for the standalone and historical entry points, then follow `lexer.rs`, `parser.rs`, and `ast.rs` to trace how authored text becomes a tree. The tree is the handoff to [lowering](lowering/README.md).

When changing a spelling, update `syntax.rs` and `grammar.ebnf` together. Syntax recognition and supported execution can move at different speeds. A construct may have an agreed grammar before lowering can provide the engine inputs it needs.

When investigating a diagnostic, trace its byte span back toward the lexer. Logical lines may join separate parts of the source, but the original buffer is the authority for locations. `diagnostics.rs` owns presentation and `quantity.rs` owns literal unit conversion. The shared validator decides whether physically well-typed inputs are valid for the model.

Use the integration tests in `../tests/parse.rs` to check the public source boundary. Use the CLI parity tests to check that equivalent Soma and YAML inputs produce the same simulation artifacts.
