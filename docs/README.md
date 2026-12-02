# SomaSim documentation

[Repository home](../README.md)

| Task | Start here |
| --- | --- |
| Install SomaSim or check supported platforms | [Release guide](release.md) |
| Edit, run, inspect, and export a simulation | [Studio guide](guides/studio.md) |
| Define cells, fields, conditions, and measurements | [Soma model guide](guides/soma-language.md) |
| Pack, edit, or move a `.somaproj` archive | [Portable projects](guides/soma-project.md) |
| Choose worker counts or run batches | [Multicore execution](engine/parallel-execution.md) |
| Build, test, profile, or package SomaSim | [Verification and packaging](verification.md) |

## Engine reference

- [Architecture](architecture.md) maps the language, engine, runtime, CLI, and Studio.
- [World transition](engine/world-transition.md) specifies phase order, rule transactions, and numerical updates.
- [Cell division](engine/cell-division.md) and [oxygen-limited growth](engine/oxygen.md) describe their numerical contracts.
- [Engine acceptance](engine/engine-acceptance.md) and [seeded replay](engine/baseline.md) document scientific checks and recorded baselines.
- [BioDynaMo porting guide](research/biodynamo.md) maps upstream mechanisms to SomaSim and explains how to compare them.
- [Rust source documentation](development/source-documentation.md) describes the project's Rustdoc conventions.

## Planning

- [MVP milestone checklist](planning/mvp-checklist.md) and [core implementation plan](planning/soma-core-implementation-plan.md) record the original milestones and design decisions.
- [Future ideas](planning/future-ideas.md) collects proposals for cell behavior, tissue exchange, and treatment models.
