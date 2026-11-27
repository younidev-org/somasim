# Authored rule transactions

The compiled type layout lives for the run. A rule invocation reads the last completed generation and can produce either an ordinary action group or independent stochastic groups. Starting observations and mutable action drafts have separate owners so the next rule cannot see a partially accepted action.

[Observation](observe.rs) interprets typed slots and transient agent handles. [Proposals](proposal.rs) turn those readings into concrete action groups in source order. [Effects](effects.rs) owns the accepted generation and lets each [transaction](effects/transaction.rs) recheck its proposals against earlier accepted groups. The [scheduler](../authored.rs) owns phase order, mechanics, and final publication. Keep numerical kernels shared with the fixed scheduler so equivalent models resolve the same geometry and transport.
