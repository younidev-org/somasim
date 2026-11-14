# SomaSim core

Start with the question you are trying to answer:

| Question | Start here |
| --- | --- |
| Where does a simulation rule belong, and when can it change the world? | [Source map](src/README.md) |
| How do I check an engine change or reproduce a failure? | [Tests](tests/README.md) |
| How do I compare the cost of a numerical change? | [Benchmarks](benches/README.md) |

`Cargo.toml` defines the crate and its benchmark target. The [world transition guide](../../docs/development/world-transition.md) is the reference for numerical equations and step semantics. Use the directory guides to find the right owner, then the module headers and Rustdoc to understand how to work with it.
