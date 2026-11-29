# SomaSim documentation

[< Back to SomaSim Studio](../README.md)

## Start development

Read the [first engine task](development/first-engine-task.md) for the baseline, scope, and acceptance checks. Follow the [verification guide](verification.md) to build the CLI, run Nextest and pnpm, and check desktop packages and VTK exports.

See the [release guide](release.md) for installer instructions, sample projects, tested limits, and issue reporting.

Use the [extensive Rust documentation standard](development/source-documentation.md) for important modules and when documenting a file extensively.

## Use Studio

Follow the [Studio guide](studio.md) to author experiments, play back runs, and export scientific results.

## Product and code

- [MVP checklist](MVP_CHECKLIST.md) defines the release sequence and the final `.soma` Studio workflow.
- [Repository layout](architecture.md) shows which layers own the language, project format, Rust engine, and Studio. It also identifies scaffold files awaiting implementation.
- [.soma language implementation](development/soma-language.md) specifies the grammar, parser, lowering, diagnostics, and acceptance checks for v0.5.
- [Portable project format](development/soma-project.md) describes archive contents and versioning.
- [Multicore execution](development/parallel-execution.md) covers worker selection and batch runs.
- [Historical model guide](model.md) documents the original fixture settings and biological rules.
- [Future ideas](future-ideas.md) describes how a tissue simulation could exchange chemicals and cells with its surroundings.

## Engine reference

- [BioDynaMo porting guide](research/biodynamo.md) maps each upstream mechanism to its Rust module and acceptance tests.
- [Cell division and contact](engine/cell-division.md) describes the numerical contract and reference measurements.
- [Oxygen-limited growth](engine/oxygen.md) describes field discretization, cell response, and reference measurements.
