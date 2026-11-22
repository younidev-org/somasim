# Authored rule transactions

The compiled type layout lives for the run. A rule invocation reads the last completed generation and can produce either an ordinary action group or independent stochastic groups. Starting observations and mutable action drafts have separate owners so the next rule cannot see a partially accepted action.

[Observation](observe.rs) interprets typed slots and transient agent handles. [Effects](effects.rs) resolves groups against the tentative generation and keeps field writes in sparse node patches. The [scheduler](../authored.rs) owns order, capacity, random draws, mechanics, and publication. Keep numerical kernels shared with the fixed scheduler so an authored model and its fixed equivalent resolve the same geometry and transport.
