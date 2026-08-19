//! Installs peck's single CSS provider.
//!
//! `style.css` is the only source of colour, radius, spacing and motion
//! tokens in the app. Widgets style themselves with its classes and
//! never load another provider; a missing token is added there, never
//! locally.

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
