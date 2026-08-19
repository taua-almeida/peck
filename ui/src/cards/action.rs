//! Card 1 — Click action (node N10): button and behaviour segmented rows
//! plus the mode hint. Copy strings are DESIGN.md-exact.

use std::cell::Cell;
use std::rc::Rc;

use gtk::prelude::*;
use gtk4 as gtk;
use peck_core::{Behaviour, MouseButton};

use crate::cards::SharedConfig;
use crate::window::Card;

/// Fills the CLICK ACTION card body.
pub fn build(card: &Card, config: &SharedConfig) {
    let initial = config.get();

    let (button_row, left, right) = segmented_pair(
        segment_with_glyph("Left", Quadrant::TopLeft),
        segment_with_glyph("Right", Quadrant::TopRight),
    );
    left.set_active(initial.button == MouseButton::Left);
    right.set_active(initial.button == MouseButton::Right);

    let (behaviour_row, repeat, hold) = segmented_pair(
        gtk::ToggleButton::with_label("Repeat"),
        gtk::ToggleButton::with_label("Hold"),
    );
    repeat.set_active(initial.behaviour == Behaviour::Repeat);
    hold.set_active(initial.behaviour == Behaviour::Hold);

    let hint = gtk::Label::new(None);
    hint.add_css_class("hint");
    hint.set_halign(gtk::Align::Start);
    hint.set_xalign(0.0);
    hint.set_wrap(true);
    hint.set_text(&hint_copy(initial.behaviour, initial.button));

    card.body.append(&button_row);
    card.body.append(&behaviour_row);
    card.body.append(&hint);

    let syncing = Rc::new(Cell::new(false));

    let on_left = {
        let config = config.clone();
        let syncing = Rc::clone(&syncing);
        move |toggle: &gtk::ToggleButton| {
            if toggle.is_active() && !syncing.get() {
                config.update(|c| c.button = MouseButton::Left);
            }
        }
    };
    left.connect_toggled(on_left);
    let on_right = {
        let config = config.clone();
        let syncing = Rc::clone(&syncing);
        move |toggle: &gtk::ToggleButton| {
            if toggle.is_active() && !syncing.get() {
                config.update(|c| c.button = MouseButton::Right);
            }
        }
    };
    right.connect_toggled(on_right);
    let on_repeat = {
        let config = config.clone();
        let syncing = Rc::clone(&syncing);
        move |toggle: &gtk::ToggleButton| {
            if toggle.is_active() && !syncing.get() {
                config.update(|c| c.behaviour = Behaviour::Repeat);
            }
        }
    };
    repeat.connect_toggled(on_repeat);
    let on_hold = {
        let config = config.clone();
        let syncing = Rc::clone(&syncing);
        move |toggle: &gtk::ToggleButton| {
            if toggle.is_active() && !syncing.get() {
                config.update(|c| c.behaviour = Behaviour::Hold);
            }
        }
    };
    hold.connect_toggled(on_hold);

    config.subscribe(move |snapshot| {
        syncing.set(true);
        left.set_active(snapshot.button == MouseButton::Left);
        right.set_active(snapshot.button == MouseButton::Right);
        repeat.set_active(snapshot.behaviour == Behaviour::Repeat);
        hold.set_active(snapshot.behaviour == Behaviour::Hold);
        hint.set_text(&hint_copy(snapshot.behaviour, snapshot.button));
        syncing.set(false);
    });
}

/// DESIGN.md hint copy; the button name follows the current selection.
fn hint_copy(behaviour: Behaviour, button: MouseButton) -> String {
    let name = match button {
        MouseButton::Left => "left",
        MouseButton::Right => "right",
    };
    match behaviour {
        Behaviour::Repeat => {
            format!("Repeat presses and releases the {name} button. Hold keeps it pressed.")
        }
        Behaviour::Hold => {
            format!("The {name} button stays pressed for as long as peck runs.")
        }
    }
}

/// A sunken track holding two mutually exclusive segments.
fn segmented_pair(
    first: gtk::ToggleButton,
    second: gtk::ToggleButton,
) -> (gtk::Box, gtk::ToggleButton, gtk::ToggleButton) {
    let track = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    track.add_css_class("segmented");
    for segment in [&first, &second] {
        segment.add_css_class("segment");
        segment.set_hexpand(true);
    }
    second.set_group(Some(&first));
    track.append(&first);
    track.append(&second);
    (track, first, second)
}

enum Quadrant {
    TopLeft,
    TopRight,
}

/// `Left` / `Right` segment content: a small mouse glyph whose top-left or
/// top-right quadrant is filled, plus the word — never "Mouse 1".
fn segment_with_glyph(label: &str, quadrant: Quadrant) -> gtk::ToggleButton {
    let glyph = gtk::Box::new(gtk::Orientation::Vertical, 0);
    glyph.add_css_class("mouse-glyph");
    glyph.set_valign(gtk::Align::Center);
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 1);
    let quadrant_left = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    quadrant_left.add_css_class("mouse-quadrant");
    let quadrant_right = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    quadrant_right.add_css_class("mouse-quadrant");
    match quadrant {
        Quadrant::TopLeft => quadrant_left.add_css_class("filled"),
        Quadrant::TopRight => quadrant_right.add_css_class("filled"),
    }
    top.append(&quadrant_left);
    top.append(&quadrant_right);
    glyph.append(&top);

    let content = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    content.set_halign(gtk::Align::Center);
    content.append(&glyph);
    content.append(&gtk::Label::new(Some(label)));

    let segment = gtk::ToggleButton::new();
    segment.set_child(Some(&content));
    segment.update_property(&[gtk::accessible::Property::Label(&format!(
        "{label} mouse button"
    ))]);
    segment
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hint_copy_matches_the_design_examples_exactly() {
        assert_eq!(
            hint_copy(Behaviour::Repeat, MouseButton::Left),
            "Repeat presses and releases the left button. Hold keeps it pressed."
        );
        assert_eq!(
            hint_copy(Behaviour::Hold, MouseButton::Right),
            "The right button stays pressed for as long as peck runs."
        );
    }
}
