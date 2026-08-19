//! The header overflow menu (node N12): About and quit-vs-hide only.
//! The tray's right-click menu (N9) mirrors these entries.

use gtk::prelude::*;
use gtk4 as gtk;

/// Attaches the ⋮ menu and registers the `about` and `hide` app actions
/// (`quit` already exists from N11).
pub fn install(
    app: &gtk::Application,
    window: &gtk::ApplicationWindow,
    overflow: &gtk::MenuButton,
) {
    let menu = gtk::gio::Menu::new();
    menu.append(Some("About"), Some("app.about"));
    menu.append(Some("Hide to tray"), Some("app.hide"));
    menu.append(Some("Quit"), Some("app.quit"));
    overflow.set_menu_model(Some(&menu));

    let about = gtk::gio::SimpleAction::new("about", None);
    {
        let window = window.clone();
        about.connect_activate(move |_, _| show_about(&window));
    }
    app.add_action(&about);

    let hide = gtk::gio::SimpleAction::new("hide", None);
    {
        let window = window.clone();
        hide.connect_activate(move |_, _| window.set_visible(false));
    }
    app.add_action(&hide);
}

/// The About window — also opened from the tray menu.
pub fn show_about(parent: &gtk::ApplicationWindow) {
    let about = gtk::AboutDialog::builder()
        .program_name("peck")
        .version(env!("CARGO_PKG_VERSION"))
        .comments("A personal autoclicker for Wayland")
        .license_type(gtk::License::MitX11)
        .transient_for(parent)
        .build();
    about.present();
}
