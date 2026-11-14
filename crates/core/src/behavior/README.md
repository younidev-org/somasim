# Behavior

Trace a biological rule through three questions. What can a model supply? What can be resolved once per population? What must be decided from observations on each step?

| Question | File |
| --- | --- |
| What settings can a caller give the engine? | [config.rs](config.rs) |
| How are those settings prepared for repeated use by a population? | [rules.rs](rules.rs) |
| What happens when a cell observes a field, encounters a neighbor, or is free to act? | [fate.rs](fate.rs), [interactions.rs](interactions.rs), [active.rs](active.rs) |

[The parent module](../behavior.rs) connects these pieces. Keep the decision here and follow it into the [scheduler](../scheduler/README.md) to see when it becomes visible. When adding a rule, identify its observation and its effect before choosing a phase.
