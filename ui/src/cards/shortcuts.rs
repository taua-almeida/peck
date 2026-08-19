//! Card 3 — Shortcuts (node N11): the Start / Stop recorder row, the
//! advanced expander for separate Start and Stop chords, and the inline
//! conflict / incomplete states. Errors never open a dialog or toast.
//!
//! Bindings go through the N5 `ShortcutService` against the live Hyprland
//! session; a triggered chord `exec`s a `gdbus` call into the running
//! app's exported actions (ADR-002), so the previously working binding
//! stays bound until a valid capture replaces it.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;
use gtk4 as gtk;
use peck_backend::shortcuts::{Chord, Commands, HyprlandHost, ShortcutService};
use peck_core::{ShortcutBinding, Shortcuts};

use crate::cards::SharedConfig;
use crate::widgets::recorder::Recorder;
use crate::window::Card;

type Service = Rc<RefCell<ShortcutService<HyprlandHost>>>;

/// Lets `main` release every bind on a clean shutdown — the service's own
/// Drop never runs once its Rc is captured by widget closures.
#[derive(Clone)]
pub struct Cleanup {
    service: Service,
}

impl Cleanup {
    pub fn clear(&self) {
        if let Err(error) = Shortcuts::clear(&mut *self.service.borrow_mut()) {
            eprintln!("peck: could not release shortcuts: {error}");
        }
    }
}

/// The session-bus call a Hyprland bind runs to reach the running peck
/// (GApplication exports `org.freedesktop.Application` for `app_id`).
fn action_command(action: &str) -> String {
    format!(
        "gdbus call --session --dest org.peck.peck --object-path /org/peck/peck \
         --method org.freedesktop.Application.ActivateAction {action} [] {{}}"
    )
}

/// Fills the SHORTCUTS card body. The returned [`Cleanup`] must be called
/// when the app shuts down.
pub fn build(card: &Card, hint_label: &gtk::Label, shared: &SharedConfig) -> Cleanup {
    let commands = Commands {
        toggle: action_command("toggle"),
        start: action_command("start"),
        stop: action_command("stop"),
    };
    let service: Service = Rc::new(RefCell::new(ShortcutService::new(HyprlandHost, commands)));

    let toggle_recorder = Recorder::new("Start / Stop");
    let start_recorder = Recorder::new("Start");
    let stop_recorder = Recorder::new("Stop");

    let separate_box = gtk::Box::new(gtk::Orientation::Vertical, 9);
    separate_box.set_margin_top(9);
    separate_box.append(start_recorder.widget());
    separate_box.append(stop_recorder.widget());

    let expander = gtk::Expander::new(Some("Use separate Start and Stop shortcuts"));
    expander.set_child(Some(&separate_box));

    card.body.append(toggle_recorder.widget());
    card.body.append(&expander);

    // -- apply plumbing ---------------------------------------------------
    {
        let service = Rc::clone(&service);
        let shared = shared.clone();
        let hint = hint_label.clone();
        toggle_recorder.set_on_apply(move |chord| {
            let binding = ShortcutBinding::Toggle {
                chord: chord.to_string(),
            };
            Shortcuts::apply(&mut *service.borrow_mut(), &binding)?;
            shared.update(|c| c.shortcut = binding.clone());
            hint.set_text(&chord.to_string());
            Ok(())
        });
    }
    {
        let service = Rc::clone(&service);
        let shared = shared.clone();
        let hint = hint_label.clone();
        let stop_recorder = stop_recorder.clone();
        start_recorder.set_on_apply(move |chord| {
            match stop_recorder.current() {
                Some(stop) => {
                    let binding = ShortcutBinding::Separate {
                        start: chord.to_string(),
                        stop: stop.to_string(),
                    };
                    Shortcuts::apply(&mut *service.borrow_mut(), &binding)?;
                    shared.update(|c| c.shortcut = binding.clone());
                    hint.set_text(&chord.to_string());
                    Ok(())
                }
                // No stop chord yet: hold the capture locally; the old
                // binding stays active until the pair is complete.
                None => Ok(()),
            }
        });
    }
    {
        let service = Rc::clone(&service);
        let shared = shared.clone();
        let hint = hint_label.clone();
        let start_recorder = start_recorder.clone();
        stop_recorder.set_on_apply(move |chord| match start_recorder.current() {
            Some(start) => {
                let binding = ShortcutBinding::Separate {
                    start: start.to_string(),
                    stop: chord.to_string(),
                };
                Shortcuts::apply(&mut *service.borrow_mut(), &binding)?;
                shared.update(|c| c.shortcut = binding.clone());
                hint.set_text(&start.to_string());
                Ok(())
            }
            None => Ok(()),
        });
    }

    // -- expander: one row <-> separate rows ------------------------------
    {
        let service = Rc::clone(&service);
        let shared = shared.clone();
        let hint = hint_label.clone();
        let toggle_recorder = toggle_recorder.clone();
        let start_recorder = start_recorder.clone();
        let stop_recorder = stop_recorder.clone();
        expander.connect_expanded_notify(move |expander| {
            let toggle_widget = toggle_recorder.widget();
            if expander.is_expanded() {
                toggle_widget.set_visible(false);
                if start_recorder.current().is_none() {
                    start_recorder.set_chord(toggle_recorder.current());
                }
                if let (Some(start), Some(stop)) =
                    (start_recorder.current(), stop_recorder.current())
                {
                    let binding = ShortcutBinding::Separate {
                        start: start.to_string(),
                        stop: stop.to_string(),
                    };
                    match Shortcuts::apply(&mut *service.borrow_mut(), &binding) {
                        Ok(()) => {
                            shared.update(|c| c.shortcut = binding.clone());
                            hint.set_text(&start.to_string());
                        }
                        Err(error) => stop_recorder.present_error(&error),
                    }
                }
            } else {
                toggle_widget.set_visible(true);
                if let Some(chord) = toggle_recorder.current() {
                    let binding = ShortcutBinding::Toggle {
                        chord: chord.to_string(),
                    };
                    match Shortcuts::apply(&mut *service.borrow_mut(), &binding) {
                        Ok(()) => {
                            shared.update(|c| c.shortcut = binding.clone());
                            hint.set_text(&chord.to_string());
                        }
                        Err(error) => toggle_recorder.present_error(&error),
                    }
                }
            }
        });
    }

    // -- initial state from config ---------------------------------------
    match shared.get().shortcut {
        ShortcutBinding::Toggle { chord } => {
            let parsed = Chord::parse(&chord).ok();
            toggle_recorder.set_chord(parsed.clone());
            if let Some(chord) = parsed {
                hint_label.set_text(&chord.to_string());
                let binding = ShortcutBinding::Toggle {
                    chord: chord.to_string(),
                };
                if let Err(error) = Shortcuts::apply(&mut *service.borrow_mut(), &binding) {
                    toggle_recorder.present_error(&error);
                }
            }
        }
        ShortcutBinding::Separate { start, stop } => {
            let start_chord = Chord::parse(&start).ok();
            let stop_chord = Chord::parse(&stop).ok();
            start_recorder.set_chord(start_chord.clone());
            stop_recorder.set_chord(stop_chord.clone());
            toggle_recorder.set_chord(start_chord.clone());
            expander.set_expanded(true);
            if let (Some(start), Some(stop)) = (start_chord, stop_chord) {
                hint_label.set_text(&start.to_string());
                let binding = ShortcutBinding::Separate {
                    start: start.to_string(),
                    stop: stop.to_string(),
                };
                if let Err(error) = Shortcuts::apply(&mut *service.borrow_mut(), &binding) {
                    start_recorder.present_error(&error);
                }
            }
        }
    }

    // The service must outlive the card; the closures above hold it.
    Cleanup { service }
}
