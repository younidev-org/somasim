# Isolated engine tests

These files are loaded as child modules of the production components they exercise. That gives tests access to internal invariants while keeping the production API focused on simulation callers.

| To isolate | File |
| --- | --- |
| Agent order, lifecycle, seeded draws, or rejection | [colony.rs](colony.rs) |
| A concentration update, grid lookup, or boundary rule | [field.rs](field.rs) |
| Force magnitude, accumulation, or displacement | [mechanics.rs](mechanics.rs) |

Use [public world tests](../world_transition.rs) when the expected result depends on the ordering between mechanisms.
