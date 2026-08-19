//! Card 4 — Tray (node N12): three switch rows bound to config with
//! immediate effect — no Apply button, no restart. Copy is DESIGN.md-exact.

use std::cell::Cell;
use std::rc::Rc;

use gtk::prelude::*;
use gtk4 as gtk;

use crate::cards::SharedConfig;
use crate::window::Card;

/// What the card needs from the app to change real tray behaviour live.
pub struct TrayHooks {
    /// Starts the tray item; false when the tray is unavailable.
    pub show: Box<dyn Fn() -> bool>,
    /// Removes the tray item.
    pub hide: Box<dyn Fn()>,
    /// The live flag `wire_close_to_tray` consults.
    pub close_to_tray: Rc<Cell<bool>>,
}

/// Fills the TRAY card body.
pub fn build(card: &Card, shared: &SharedConfig, hooks: TrayHooks) {
    let initial = shared.get().tray;

    let (show_row, show_switch) = switch_row("Show tray icon", initial.show_icon);
    let (close_row, close_switch) = switch_row("Close window to tray", initial.close_to_tray);
    let (minimized_row, minimized_switch) = switch_row("Start minimized", initial.start_minimized);

    let footnote = gtk::Label::new(Some("Appears in Waybar's tray module."));
    footnote.add_css_class("hint");
    footnote.set_halign(gtk::Align::Start);

    card.body.append(&show_row);
    card.body.append(&divider());
    card.body.append(&close_row);
    card.body.append(&divider());
    card.body.append(&minimized_row);
    card.body.append(&footnote);

    let syncing = Rc::new(Cell::new(false));

    {
        let shared = shared.clone();
        let syncing = Rc::clone(&syncing);
        show_switch.connect_active_notify(move |switch| {
            if syncing.get() {
                return;
            }
            let wanted = switch.is_active();
            let effective = if wanted {
                let started = (hooks.show)();
                if !started {
                    syncing.set(true);
                    switch.set_active(false);
                    syncing.set(false);
                }
                started
            } else {
                (hooks.hide)();
                false
            };
            shared.update(|c| c.tray.show_icon = effective);
        });
    }
    {
        let shared = shared.clone();
        let syncing = Rc::clone(&syncing);
        let flag = Rc::clone(&hooks.close_to_tray);
        close_switch.connect_active_notify(move |switch| {
            if syncing.get() {
                return;
            }
            let active = switch.is_active();
            flag.set(active);
            shared.update(|c| c.tray.close_to_tray = active);
        });
    }
    {
        let shared = shared.clone();
        let syncing = Rc::clone(&syncing);
        minimized_switch.connect_active_notify(move |switch| {
            if syncing.get() {
                return;
            }
            let active = switch.is_active();
            shared.update(|c| c.tray.start_minimized = active);
        });
    }
}

fn switch_row(label_text: &str, active: bool) -> (gtk::Box, gtk::Switch) {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let label = gtk::Label::new(Some(label_text));
    label.add_css_class("field-label");
    label.set_halign(gtk::Align::Start);
    label.set_hexpand(true);
    label.set_xalign(0.0);
    let switch = gtk::Switch::new();
    switch.set_active(active);
    switch.set_valign(gtk::Align::Center);
    switch.update_property(&[gtk::accessible::Property::Label(label_text)]);
    row.append(&label);
    row.append(&switch);
    (row, switch)
}

fn divider() -> gtk::Box {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    line.add_css_class("divider");
    line
}
