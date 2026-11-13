//! Generates Tauri's bundled app metadata and frontend asset integration.

/// Run the Tauri build hook before compiling Studio. Cargo invokes this entry point so desktop
/// configuration and platform resources are available to the application build.
fn main() {
    tauri_build::build();
}
