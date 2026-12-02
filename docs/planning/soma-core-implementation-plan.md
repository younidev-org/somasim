# Soma core implementation plan

This page records the original implementation sequence and its acceptance goals. See the [Soma model guide](../guides/soma-language.md) for what authors can run and the [world transition contract](../engine/world-transition.md) for implemented semantics.

| Sequence | Design goal | Acceptance case |
| --- | --- | --- |
| 1. Resolve inputs | Lower names, units, rule programs, and settings before constructing the engine. Keep source spans at the language boundary. | Run founder division and coupled signaling through the old and new interfaces and compare scientific outputs. |
| 2. Add typed agent state | Give each agent a stable ID, type and population identity, age, and typed state. Resolve inheritance and abstract types before seeding. | Compare inherited and explicit definitions under the same seed. |
| 3. Stage authored rules | Read the starting snapshot, evaluate groups in stable order, and atomically accept or reject each group's effects. | Verify precedence, guarded missing observations, deterministic draws, and rollback on rejection. |
| 4. Combine field effects | Share field-node lookup and withdrawal order across fixed uptake and authored exchange. Credit stores with the amount actually removed. | Competing withdrawals of 4 fmol each from 5 fmol receive 4 and 1 fmol in order. Verify fixed faces, rollback, and balance at two grid resolutions. |
| 5. Deliver lifecycle events | Keep the parent ID, assign a new daughter ID, and queue creation and division events. Split amount state independently of the volume ratio. | A 10 fmol store becomes two 5 fmol stores under a 2:1 volume split. Verify single delivery of each event and rollback on rejection. |
| 6. Model containment | Track a single parent per contained agent. Keep identity through release and exclude contained agents from world contact. | Exercise competing captures, cycle rejection, nested release, recursive deletion, field routing, and capacity failure. |
| 7. Extend spatial supply | Share cylinder membership across seeding, supply, and measurements. Resolve delivery and recruitment windows to whole steps. | Check clearance at sides and caps, equal total delivery over different node counts, exact window boundaries, and rejected recruitment at capacity. |
| 8. Integrate physical forces | Reuse the pinned spherical pair law with an explicit, versioned mobility or drag model. | Test unit conversion, analytic displacement, caps, zero-distance handling, and parity for the existing model-unit mode. |
| 9. Publish measurements | Sample counts and field means from the completed state, with archived inputs and versioned results. | Compare isolated rules and the [tissue repair feature case](../../crates/language/examples/tissue-repair.soma) through parsing, validation, execution, and playback. Compare worker counts against the sequential reference. |

Use the [BioDynaMo comparison procedure](../research/biodynamo.md#cross-engine-comparison-procedure) for shared mechanisms. Match numeric inputs and account for boundary, traversal, and random-draw differences. Derive separate analytic expectations for Soma's authored transactions and ownership rules.

## Design proposals

See [future ideas](future-ideas.md) for treatment schedules, delivery, recruitment, and additional tissue behaviors.

For physical force integration, the proposed overdamped update is `displacement = mobility × force × Δt`. A physical mode would resolve repulsion and attraction in nN/µm, adherence in nN, and mobility in µm/(nN·min). Its contract needs a policy for coincident centers, adherence at equality, and whether mobility is global or per type. Record the solver version and effective parameters in the run.

Use [verification and packaging](../verification.md) for the current replay, numerical, and artifact checks.
