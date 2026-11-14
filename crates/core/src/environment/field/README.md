# Scalar field

Follow a concentration through its lifetime. [setup.rs](setup.rs) prepares the grid and turns region membership into values and source increments. [The parent grid](../field.rs) provides the common coordinate lookup for sampling, gradients, and exchange. [transport.rs](transport.rs) uses the resulting concentrations and prepared sources to produce the next field state.

Changes to physical coordinates or boundary policy can affect all three files. Review them together when changing which nodes represent a position or which nodes can evolve. Changes to the stencil belong in transport and should be checked against the existing boundary cases.
