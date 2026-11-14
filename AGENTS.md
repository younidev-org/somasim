# SomaSim source documentation

Follow the [extensive Rust documentation standard](docs/development/source-documentation.md) for new or changed code in important modules. When a maintainer asks to **document a file extensively**, apply the full standard to the named file, including private declarations and function bodies. Use the core engine sources as the reference.

Whenever you edit `crates/core/src/`, update the affected Rustdoc and inline explanations in the same change. Check callers and neighboring modules for comments that describe the old contract. Update the [world transition guide](docs/development/world-transition.md) when the change affects phase order, visibility, numerical behavior, or replay.

Format each Rustdoc parameter entry as ``/// - `name`: Description.``
