# Environment

Decide whether a change concerns **who is nearby**, **how cells move on contact**, or **how concentrations change**. These questions share world coordinates and have different numerical contracts.

[spatial.rs](spatial.rs) gives both behavior and mechanics a candidate search. Each caller owns its exact eligibility or distance checks. [mechanics.rs](mechanics.rs) and its [solvers](mechanics/README.md) own contact and walls. [field.rs](field.rs) and its [submodules](field/README.md) own the grid that cells sense and exchange with. [mod.rs](mod.rs) provides the entry points used by the rest of the engine.
