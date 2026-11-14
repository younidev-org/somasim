# Contact mechanics

The first question when changing a contact solver is whether a pair should see earlier corrections in its pass. That determines when it is safe to read centers, rebuild candidates, or distribute work across threads.

[forces.rs](forces.rs) separates force accumulation on a snapshot from displacement. [relaxation.rs](relaxation.rs) uses earlier corrections during the same sweep. Both share wall confinement in [the parent module](../mechanics.rs), which is also used during seeding. For parallel work, identify the force solver’s read snapshot and accumulation order before changing traversal.
