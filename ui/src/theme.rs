//! Installs peck's single CSS provider (node N8).
//!
//! `style.css` is the only source of colour, radius, spacing and motion
//! tokens in the app. Later nodes style themselves with its classes and
//! never load another provider (AGENTS.md, risk R3). A missing token is a
//! contract change to N8, not a local addition.

use gtk::gdk;
use gtk4 as gtk;

/// Loads `style.css` for the default display. Errors instead of panicking
/// when no display exists (e.g. launched outside a session).
pub fn install() -> Result<(), &'static str> {
    let display = gdk::Display::default().ok_or("no default display")?;
    let provider = gtk::CssProvider::new();
    provider.load_from_string(include_str!("style.css"));
    gtk::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    Ok(())
}
