# Engine benchmarks

[engine.rs](engine.rs) measures contact and scalar transport independently through Criterion. Use it to compare a numerical change on equivalent starting states. Whole-run performance questions, including setup, coupled rules, and export, belong in the [engine acceptance suite](../../../docs/development/engine-acceptance.md).

Run the local kernels with `cargo bench --locked -p somasim-core --bench engine`.
