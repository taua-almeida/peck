//! The 440 px window shell (node N8): header, card scaffolding, footer.
//!
//! Card *contents* belong to later nodes; this module only provides the
//! frames and exposes mounting points through [`Shell`] so those nodes
//! never edit this file.

use gtk::prelude::*;
use gtk4 as gtk;

/// One card frame with its title row and empty body, ready for a later
/// node to fill.
pub struct Card {
    pub frame: gtk::Frame,
    pub title_row: gtk::Box,
    pub title: gtk::Label,
    pub body: gtk::Box,
}

/// Every widget a later node needs to reach.
pub struct Shell {
    pub window: gtk::ApplicationWindow,
    pub hatched_bar: gtk::Box,
    pub status_pill: gtk::Box,
    pub pill_dot: gtk::Box,
    pub pill_label: gtk::Label,
    pub overflow_button: gtk::MenuButton,
    pub action_card: Card,
    pub timing_card: Card,
    pub shortcuts_card: Card,
    pub tray_card: Card,
    pub primary_button: gtk::Button,
    pub primary_glyph: gtk::Box,
    pub primary_label: gtk::Label,
    pub shortcut_hint: gtk::Label,
}

/// Builds the shell for `app`. Copy strings are DESIGN.md-exact.
pub fn build(app: &gtk::Application) -> Shell {
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("peck")
        .default_width(440)
        .resizable(false)
        .build();
    window.add_css_class("peck-window");

    // -- header ----------------------------------------------------------
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    header.add_css_class("peck-header");

    let icon_bytes = gtk::glib::Bytes::from_static(include_bytes!(
        "../../assets/icons/hicolor/64x64/apps/peck.png"
    ));
    let icon = match gtk::gdk::Texture::from_bytes(&icon_bytes) {
        Ok(texture) => gtk::Image::from_paintable(Some(&texture)),
        Err(_) => gtk::Image::new(),
    };
    icon.set_pixel_size(20);
    header.append(&icon);

    let wordmark = gtk::Label::new(Some("peck"));
    wordmark.add_css_class("wordmark");
    wordmark.set_margin_start(8);
    header.append(&wordmark);

    let status_pill = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    status_pill.add_css_class("status-pill");
    status_pill.add_css_class("idle");
    status_pill.set_valign(gtk::Align::Center);
    status_pill.set_margin_start(10);
    let pill_dot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    pill_dot.add_css_class("pill-dot");
    pill_dot.set_valign(gtk::Align::Center);
    let pill_label = gtk::Label::new(Some("Idle"));
    pill_label.add_css_class("pill-label");
    status_pill.append(&pill_dot);
    status_pill.append(&pill_label);
    header.append(&status_pill);

    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    header.append(&spacer);

    let overflow_button = gtk::MenuButton::new();
    let overflow_glyph = gtk::Label::new(Some("⋮"));
    overflow_button.set_child(Some(&overflow_glyph));
    overflow_button.add_css_class("overflow-button");
    overflow_button.set_valign(gtk::Align::Center);
    overflow_button.set_always_show_arrow(false);
    overflow_button.set_has_frame(false);
    overflow_button.update_property(&[gtk::accessible::Property::Label("More options")]);
    header.append(&overflow_button);

    let handle = gtk::WindowHandle::new();
    handle.set_child(Some(&header));
    window.set_titlebar(Some(&handle));

    // -- content: four card frames, bodies filled by later nodes ---------
    let content = gtk::Box::new(gtk::Orientation::Vertical, 10);
    content.add_css_class("content");

    let action_card = card("CLICK ACTION");
    let timing_card = card("TIMING");
    let shortcuts_card = card("SHORTCUTS");
    let tray_card = card("TRAY");
    for c in [&action_card, &timing_card, &shortcuts_card, &tray_card] {
        content.append(&c.frame);
    }

    // -- footer ----------------------------------------------------------
    let footer = gtk::Box::new(gtk::Orientation::Vertical, 6);
    footer.add_css_class("footer-bar");

    let primary_button = gtk::Button::new();
    primary_button.add_css_class("primary-action");
    let primary_content = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    primary_content.set_halign(gtk::Align::Center);
    let primary_glyph = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    primary_glyph.add_css_class("primary-glyph");
    primary_glyph.set_valign(gtk::Align::Center);
    let primary_label = gtk::Label::new(Some("Start clicking"));
    primary_content.append(&primary_glyph);
    primary_content.append(&primary_label);
    primary_button.set_child(Some(&primary_content));
    primary_button.update_property(&[gtk::accessible::Property::Label("Start clicking")]);
    footer.append(&primary_button);

    let shortcut_hint = gtk::Label::new(Some("Super + Shift + C"));
    shortcut_hint.add_css_class("shortcut-hint");
    shortcut_hint.set_halign(gtk::Align::Center);
    footer.append(&shortcut_hint);

    // -- assembly ---------------------------------------------------------
    let hatched_bar = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    hatched_bar.add_css_class("hatched-bar");
    hatched_bar.set_visible(false);

    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.append(&hatched_bar);
    root.append(&content);
    root.append(&footer);
    window.set_child(Some(&root));

    Shell {
        window,
        hatched_bar,
        status_pill,
        pill_dot,
        pill_label,
        overflow_button,
        action_card,
        timing_card,
        shortcuts_card,
        tray_card,
        primary_button,
        primary_glyph,
        primary_label,
        shortcut_hint,
    }
}

fn card(title: &str) -> Card {
    let frame = gtk::Frame::new(None);
    frame.add_css_class("card");
    let inner = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let title_row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let title_label = gtk::Label::new(Some(title));
    title_label.add_css_class("card-title");
    title_label.set_halign(gtk::Align::Start);
    title_row.append(&title_label);
    let body = gtk::Box::new(gtk::Orientation::Vertical, 8);
    inner.append(&title_row);
    inner.append(&body);
    frame.set_child(Some(&inner));
    Card {
        frame,
        title_row,
        title: title_label,
        body,
    }
}
