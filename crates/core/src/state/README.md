# World ownership

Use the smallest owner that can make a state change coherent. [agent.rs](agent.rs) connects stable identity to ordered storage, [colony.rs](colony.rs) ties that storage to population rules and the run’s random stream, and [world.rs](world.rs) connects the colony to fields and completed time. [mod.rs](mod.rs) exposes these owners to the engine.

Inputs from a loader enter through checked world construction, with [world_validation.rs](world_validation.rs) checking the relationships between inputs before founders are seeded. During execution, follow the scheduler for phase order and this directory for what remains observable after a successful or rejected step.
