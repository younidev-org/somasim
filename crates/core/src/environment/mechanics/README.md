# Contact mechanics

The first question when changing a contact solver is whether a pair should see earlier corrections in its pass. That determines when it is safe to read centers, rebuild candidates, or distribute work across threads.

[forces.rs](forces.rs) separates force accumulation on a snapshot from displacement. [relaxation.rs](relaxation.rs) uses earlier corrections during the same sweep. [snapshot.rs](snapshot.rs) gives each destination its own correction sum from frozen geometry so workers can update independent cells without a central merge. All three share wall confinement in [the parent module](../mechanics.rs), which is also used during seeding.
