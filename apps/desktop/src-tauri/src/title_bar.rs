//! Linux title-bar styling. GTK owns window controls and drag behavior, while Studio
//! owns the bar colors so an independent desktop theme cannot override the selection.

use anyhow::{Context, Result};
use gtk::{
    CssProvider, HeaderBar, STYLE_PROVIDER_PRIORITY_APPLICATION, StyleContext, gdk::Screen,
    prelude::*,
};
use tauri::{Theme, WebviewWindow};

/// Install the GTK header before mapping the window. GTK uses the header as native
/// client-side decoration and supplies the platform's window controls.
///
/// # Parameters
/// - `window`: Studio window created hidden in the Tauri configuration.
///
/// # Returns
/// Success when the window can be shown with its styled header.
///
/// # Errors
/// Reports an unavailable GTK window, screen, or invalid title-bar stylesheet.
pub(super) fn install(window: &WebviewWindow) -> Result<()> {
    // The setup hook runs on the GTK thread before the first show.
    let native = window.gtk_window()?;
    // Scope the application provider by a class that only the Studio header uses.
    let provider = CssProvider::new();
    provider
        .load_from_data(include_bytes!("title_bar.css"))
        .context("loading Studio title-bar styling")?;
    let screen = Screen::default().context("finding the Studio window screen")?;
    StyleContext::add_provider_for_screen(&screen, &provider, STYLE_PROVIDER_PRIORITY_APPLICATION);
    // Retain the configured title and the desktop's button layout.
    let header = HeaderBar::new();
    header.set_title(Some(&window.title()?));
    header.set_has_subtitle(false);
    header.set_show_close_button(true);
    header.style_context().add_class("somasim-titlebar");
    native.set_titlebar(Some(&header));
    // Match GTK at first paint. The webview applies the saved Studio preference next.
    apply(window, window.theme()?)?;
    header.show();
    Ok(())
}

/// Apply the selected palette to the GTK header on the native UI thread.
///
/// # Parameters
/// - `window`: Studio window with the installed header.
/// - `theme`: Current appearance used by the webview.
///
/// # Returns
/// Success after updating the header's style class.
///
/// # Errors
/// Reports an unavailable GTK window or header.
pub(super) fn apply(window: &WebviewWindow, theme: Theme) -> Result<()> {
    // Change only the scoped header class so GTK can restyle the controls with the bar.
    let header = window
        .gtk_window()?
        .titlebar()
        .context("finding the Studio title bar")?;
    let style = header.style_context();
    if theme == Theme::Dark {
        style.add_class("studio-dark");
    } else {
        style.remove_class("studio-dark");
    }
    Ok(())
}
