//! The key-chip recorder widget (node N11): one row of
//! `label · chip field · Record`, with capture, conflict (red) and
//! incomplete (amber) states rendered inline below the row — never a
//! dialog, never a toast.
//!
//! The widget never unbinds anything itself: a captured chord is handed to
//! `on_apply`, and only a successful apply replaces the current chord, so
//! the previously working binding stays active through every failure.
//!
//! Modifier-less captures are allowed but not applied silently: the amber
//! row warns what a bare key costs (it is grabbed from every application)
//! and asks for confirmation before binding.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::glib::translate::IntoGlib;
use gtk::prelude::*;
use gtk4 as gtk;
use peck_backend::shortcuts::{Chord, Mods, ShortcutError};

type ApplyFn = Box<dyn Fn(&Chord) -> Result<(), ShortcutError>>;

/// One recorder row plus its inline error area.
#[derive(Clone)]
pub struct Recorder {
    inner: Rc<State>,
}

struct State {
    root: gtk::Box,
    field: gtk::Box,
    chips: gtk::Box,
    capture_hint: gtk::Box,
    empty_hint: gtk::Label,
    record_button: gtk::Button,
    error_row: gtk::Box,
    error_icon: gtk::Label,
    error_text: gtk::Label,
    use_anyway_button: gtk::Button,
    revert_button: gtk::Button,
    again_button: gtk::Button,
    current: RefCell<Option<Chord>>,
    pending: RefCell<Option<Chord>>,
    capturing: Cell<bool>,
    on_apply: RefCell<Option<ApplyFn>>,
}

impl Recorder {
    /// Builds the row. `row_label` is the field label (`Start / Stop`,
    /// `Start`, `Stop`).
    pub fn new(row_label: &str) -> Self {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 8);

        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let label = gtk::Label::new(Some(row_label));
        label.add_css_class("field-label");
        label.set_width_chars(9);
        label.set_xalign(0.0);

        let field = gtk::Box::new(gtk::Orientation::Horizontal, 5);
        field.add_css_class("recorder-field");
        field.set_hexpand(true);
        field.set_focusable(true);

        let chips = gtk::Box::new(gtk::Orientation::Horizontal, 5);
        chips.set_valign(gtk::Align::Center);
        let empty_hint = gtk::Label::new(Some("Not set"));
        empty_hint.add_css_class("hint-faint");
        empty_hint.set_valign(gtk::Align::Center);
        empty_hint.set_visible(false);

        let capture_hint = gtk::Box::new(gtk::Orientation::Horizontal, 7);
        capture_hint.set_valign(gtk::Align::Center);
        let capture_dot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        capture_dot.add_css_class("capture-dot");
        capture_dot.set_valign(gtk::Align::Center);
        let capture_label = gtk::Label::new(Some("Press keys…"));
        capture_label.add_css_class("capture-hint");
        capture_hint.append(&capture_dot);
        capture_hint.append(&capture_label);
        capture_hint.set_visible(false);

        field.append(&chips);
        field.append(&empty_hint);
        field.append(&capture_hint);

        let record_button = gtk::Button::with_label("Record");
        record_button.add_css_class("secondary");
        record_button.update_property(&[gtk::accessible::Property::Label(&format!(
            "Record {row_label} shortcut"
        ))]);

        row.append(&label);
        row.append(&field);
        row.append(&record_button);

        // Inline error row: icon + sentence, then the two actions.
        let error_row = gtk::Box::new(gtk::Orientation::Vertical, 8);
        error_row.add_css_class("inline-row");
        error_row.set_visible(false);
        let error_top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let error_icon = gtk::Label::new(Some("!"));
        error_icon.add_css_class("inline-icon");
        error_icon.set_valign(gtk::Align::Start);
        let error_text = gtk::Label::new(None);
        error_text.add_css_class("inline-text");
        error_text.set_wrap(true);
        error_text.set_xalign(0.0);
        error_text.set_hexpand(true);
        error_top.append(&error_icon);
        error_top.append(&error_text);
        let error_actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let use_anyway_button = gtk::Button::with_label("Use anyway");
        use_anyway_button.add_css_class("secondary");
        use_anyway_button.set_visible(false);
        let revert_button = gtk::Button::new();
        revert_button.add_css_class("secondary");
        let again_button = gtk::Button::with_label("Record again");
        again_button.add_css_class("secondary");
        error_actions.append(&use_anyway_button);
        error_actions.append(&revert_button);
        error_actions.append(&again_button);
        error_row.append(&error_top);
        error_row.append(&error_actions);

        root.append(&row);
        root.append(&error_row);

        let recorder = Self {
            inner: Rc::new(State {
                root,
                field,
                chips,
                capture_hint,
                empty_hint,
                record_button,
                error_row,
                error_icon,
                error_text,
                use_anyway_button,
                revert_button,
                again_button,
                current: RefCell::new(None),
                pending: RefCell::new(None),
                capturing: Cell::new(false),
                on_apply: RefCell::new(None),
            }),
        };
        recorder.wire();
        recorder.render_chips();
        recorder
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.inner.root
    }

    /// Registers the closure that tries to bind a captured chord.
    pub fn set_on_apply(&self, apply: impl Fn(&Chord) -> Result<(), ShortcutError> + 'static) {
        *self.inner.on_apply.borrow_mut() = Some(Box::new(apply));
    }

    pub fn current(&self) -> Option<Chord> {
        self.inner.current.borrow().clone()
    }

    /// Sets the working chord without going through capture (initial state
    /// or an external change). Clears any error presentation.
    pub fn set_chord(&self, chord: Option<Chord>) {
        *self.inner.current.borrow_mut() = chord;
        self.clear_error();
        self.stop_capture();
        self.render_chips();
    }

    /// Shows an error state produced outside a capture (e.g. the startup
    /// apply failing because the configured chord is taken).
    pub fn present_error(&self, error: &ShortcutError) {
        self.show_error(error);
    }

    // -- internals --------------------------------------------------------

    fn wire(&self) {
        let state = Rc::downgrade(&self.inner);
        self.inner.record_button.connect_clicked(move |_| {
            if let Some(state) = state.upgrade() {
                let recorder = Recorder { inner: state };
                if recorder.inner.capturing.get() {
                    recorder.cancel_capture();
                } else {
                    recorder.start_capture();
                }
            }
        });

        let keys = gtk::EventControllerKey::new();
        let state = Rc::downgrade(&self.inner);
        keys.connect_key_pressed(move |_, keyval, _code, modifiers| {
            let Some(state) = state.upgrade() else {
                return gtk::glib::Propagation::Proceed;
            };
            let recorder = Recorder { inner: state };
            if !recorder.inner.capturing.get() {
                return gtk::glib::Propagation::Proceed;
            }
            if keyval == gtk::gdk::Key::Escape {
                recorder.cancel_capture();
                return gtk::glib::Propagation::Stop;
            }
            if is_modifier_key(keyval) {
                return gtk::glib::Propagation::Stop;
            }
            if let Some(chord) = chord_from_event(keyval, modifiers) {
                recorder.finish_capture(&chord);
            }
            gtk::glib::Propagation::Stop
        });
        self.inner.field.add_controller(keys);

        let state = Rc::downgrade(&self.inner);
        self.inner.use_anyway_button.connect_clicked(move |_| {
            if let Some(state) = state.upgrade() {
                let recorder = Recorder { inner: state };
                let pending = recorder.inner.pending.borrow_mut().take();
                if let Some(chord) = pending {
                    recorder.apply_chord(&chord);
                }
            }
        });

        let state = Rc::downgrade(&self.inner);
        self.inner.revert_button.connect_clicked(move |_| {
            if let Some(state) = state.upgrade() {
                let recorder = Recorder { inner: state };
                // The previous binding was never unbound; just restore the
                // presentation.
                recorder.clear_error();
                recorder.stop_capture();
                recorder.render_chips();
            }
        });

        let state = Rc::downgrade(&self.inner);
        self.inner.again_button.connect_clicked(move |_| {
            if let Some(state) = state.upgrade() {
                let recorder = Recorder { inner: state };
                recorder.clear_error();
                recorder.start_capture();
            }
        });
    }

    fn start_capture(&self) {
        self.clear_error();
        self.inner.capturing.set(true);
        self.inner.field.add_css_class("capturing");
        self.inner.chips.set_visible(false);
        self.inner.empty_hint.set_visible(false);
        self.inner.capture_hint.set_visible(true);
        self.inner.record_button.set_label("Cancel");
        self.inner.field.grab_focus();
    }

    fn cancel_capture(&self) {
        self.stop_capture();
        self.render_chips();
    }

    fn stop_capture(&self) {
        self.inner.capturing.set(false);
        self.inner.field.remove_css_class("capturing");
        self.inner.capture_hint.set_visible(false);
        self.inner.record_button.set_label("Record");
    }

    fn finish_capture(&self, chord: &Chord) {
        self.stop_capture();
        if chord.is_bare() {
            // Allowed, but never applied silently: the previous binding
            // stays live until the warning is confirmed.
            *self.inner.pending.borrow_mut() = Some(chord.clone());
            self.render_rejected_chips(chord);
            self.show_warning(chord);
            return;
        }
        self.apply_chord(chord);
    }

    /// Runs `on_apply`; success adopts the chord, a conflict shows red.
    fn apply_chord(&self, chord: &Chord) {
        let applied = match self.inner.on_apply.borrow().as_ref() {
            Some(apply) => apply(chord),
            None => Ok(()),
        };
        match applied {
            Ok(()) => {
                *self.inner.current.borrow_mut() = Some(chord.clone());
                self.clear_error();
                self.render_chips();
            }
            Err(error) => {
                // Previous binding stays; show the rejected capture.
                self.render_rejected_chips(chord);
                self.show_error(&error);
            }
        }
    }

    /// The amber, non-blocking warning for a modifier-less capture.
    fn show_warning(&self, chord: &Chord) {
        self.present_row("incomplete", "warn", &bare_key_warning(chord));
        self.inner.use_anyway_button.set_visible(true);
    }

    fn show_error(&self, error: &ShortcutError) {
        self.present_row("conflict", "danger", &error.to_string());
    }

    fn present_row(&self, field_class: &str, row_class: &str, text: &str) {
        for c in ["conflict", "incomplete"] {
            self.inner.field.remove_css_class(c);
        }
        for c in ["danger", "warn"] {
            self.inner.error_row.remove_css_class(c);
        }
        self.inner.field.add_css_class(field_class);
        self.inner.error_row.add_css_class(row_class);
        self.inner.error_text.set_text(text);
        self.inner.error_icon.set_text("!");
        self.inner.use_anyway_button.set_visible(false);
        match self.current() {
            Some(previous) => {
                self.inner
                    .revert_button
                    .set_label(&format!("Revert to {previous}"));
                self.inner.revert_button.set_visible(true);
            }
            None => self.inner.revert_button.set_visible(false),
        }
        self.inner.error_row.set_visible(true);
    }

    fn clear_error(&self) {
        for c in ["conflict", "incomplete"] {
            self.inner.field.remove_css_class(c);
        }
        self.inner.error_row.set_visible(false);
        self.inner.use_anyway_button.set_visible(false);
        *self.inner.pending.borrow_mut() = None;
    }

    /// Chips for the current working chord.
    fn render_chips(&self) {
        match self.current() {
            Some(chord) => self.render_chord_chips(&chord),
            None => {
                clear_children(&self.inner.chips);
                self.inner.chips.set_visible(true);
                self.inner.empty_hint.set_visible(true);
            }
        }
    }

    fn render_chord_chips(&self, chord: &Chord) {
        self.inner.empty_hint.set_visible(false);
        fill_chips(&self.inner.chips, chord);
        self.inner.chips.set_visible(true);
    }

    /// Chips for a rejected capture (styled by the field's error class).
    fn render_rejected_chips(&self, chord: &Chord) {
        self.inner.empty_hint.set_visible(false);
        fill_chips(&self.inner.chips, chord);
        self.inner.chips.set_visible(true);
    }
}

fn clear_children(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

/// `Super + Shift + C` → chips [Super] + [Shift] + [C] with dim `+`.
fn fill_chips(container: &gtk::Box, chord: &Chord) {
    clear_children(container);
    let parts: Vec<String> = chord.to_string().split(" + ").map(str::to_owned).collect();
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            let plus = gtk::Label::new(Some("+"));
            plus.add_css_class("chip-plus");
            container.append(&plus);
        }
        let chip = gtk::Label::new(Some(part));
        chip.add_css_class("key-chip");
        container.append(&chip);
    }
}

/// The amber warning for a modifier-less capture. Keys hit during normal
/// typing get the sharper copy; everything else (F-keys, navigation keys)
/// gets the global-grab copy.
fn bare_key_warning(chord: &Chord) -> String {
    if is_typing_key(&chord.key) {
        format!(
            "`{0}` alone fires while typing — every `{0}` in any app will start or stop peck.",
            chord.key
        )
    } else {
        format!(
            "`{0}` alone works, but other apps lose `{0}` entirely while peck runs.",
            chord.key
        )
    }
}

/// Keys produced by ordinary text entry. Single characters cover letters,
/// digits and shifted symbols; the list covers punctuation and whitespace
/// keys whose names are words.
fn is_typing_key(key: &str) -> bool {
    key.chars().count() == 1
        || matches!(
            key,
            "Space"
                | "Tab"
                | "Return"
                | "Backspace"
                | "Comma"
                | "Period"
                | "Slash"
                | "Semicolon"
                | "Apostrophe"
                | "Minus"
                | "Equal"
                | "Grave"
                | "Bracketleft"
                | "Bracketright"
                | "Backslash"
        )
}

/// True for keyvals that are themselves modifiers (Shift_L … Hyper_R).
fn is_modifier_key(keyval: gtk::gdk::Key) -> bool {
    let raw: u32 = keyval.into_glib();
    (0xffe1..=0xffee).contains(&raw) || raw == 0xfe03 // ISO_Level3_Shift
}

/// Builds a chord from a completed key press.
fn chord_from_event(keyval: gtk::gdk::Key, modifiers: gtk::gdk::ModifierType) -> Option<Chord> {
    let name = keyval.name()?;
    let mods = Mods {
        sup: modifiers
            .intersects(gtk::gdk::ModifierType::SUPER_MASK | gtk::gdk::ModifierType::META_MASK),
        ctrl: modifiers.contains(gtk::gdk::ModifierType::CONTROL_MASK),
        alt: modifiers.contains(gtk::gdk::ModifierType::ALT_MASK),
        shift: modifiers.contains(gtk::gdk::ModifierType::SHIFT_MASK),
    };
    let display = if mods.any() {
        let mut parts = Vec::new();
        if mods.sup {
            parts.push("Super");
        }
        if mods.ctrl {
            parts.push("Ctrl");
        }
        if mods.alt {
            parts.push("Alt");
        }
        if mods.shift {
            parts.push("Shift");
        }
        format!("{} + {}", parts.join(" + "), name)
    } else {
        name.to_string()
    };
    Chord::parse(&display).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_keys_get_the_fires_while_typing_warning() {
        let chord = Chord::parse("C").unwrap();
        assert_eq!(
            bare_key_warning(&chord),
            "`C` alone fires while typing — every `C` in any app will start or stop peck."
        );
        assert!(is_typing_key("C"));
        assert!(is_typing_key("7"));
        assert!(is_typing_key("Space"));
    }

    #[test]
    fn non_typing_keys_get_the_global_grab_warning() {
        let chord = Chord::parse("F8").unwrap();
        assert_eq!(
            bare_key_warning(&chord),
            "`F8` alone works, but other apps lose `F8` entirely while peck runs."
        );
        assert!(!is_typing_key("F8"));
        assert!(!is_typing_key("Home"));
    }
}
