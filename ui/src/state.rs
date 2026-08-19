//! Active-state choreography (node N13): the real click engine wired into
//! the UI, with the four redundant cues from DESIGN.md — hatched top bar,
//! Active pill, relabelled primary button, and configuration cards
//! collapsed to locked read-only summaries. The Timing card becomes a live
//! readout while active. Exactly one pulse effect runs (the CSS owns it).

use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;
use gtk4 as gtk;
use peck_backend::{Engine, GuardedPointer, WaylandPointer};
use peck_core::{Behaviour, Clicker, Config, MouseButton, RunLimit, RunState, ShortcutBinding};

use crate::cards::SharedConfig;
use crate::cards::timing::{clicks_per_sec_copy, humanize};
use crate::tray::Tray;
use crate::window::{Card, Shell};

type SummaryFill = Box<dyn Fn(&gtk::Box, &Config)>;

/// One collapsible card: its live body, the injected summary, and the
/// `Locked` tag in the title row.
struct CardLock {
    body: gtk::Box,
    summary: gtk::Box,
    locked_tag: gtk::Label,
    fill: SummaryFill,
}

impl CardLock {
    fn new(card: &Card, fill: SummaryFill) -> Self {
        let summary = gtk::Box::new(gtk::Orientation::Vertical, 4);
        summary.add_css_class("locked-summary");
        summary.set_visible(false);
        if let Some(inner) = card.body.parent().and_downcast::<gtk::Box>() {
            inner.append(&summary);
        }
        // Right-align the tag; the timing card's title row already ends
        // with an expanding spacer + note, the others hold just the title.
        if card.title_row.last_child().as_ref() == Some(card.title.upcast_ref()) {
            let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            spacer.set_hexpand(true);
            card.title_row.append(&spacer);
        }
        let locked_tag = gtk::Label::new(Some("Locked"));
        locked_tag.add_css_class("locked-tag");
        locked_tag.set_visible(false);
        card.title_row.append(&locked_tag);
        Self {
            body: card.body.clone(),
            summary,
            locked_tag,
            fill,
        }
    }

    fn lock(&self, config: &Config) {
        clear_children(&self.summary);
        (self.fill)(&self.summary, config);
        self.body.set_visible(false);
        self.summary.set_visible(true);
        self.locked_tag.set_visible(true);
    }

    fn unlock(&self) {
        self.summary.set_visible(false);
        self.locked_tag.set_visible(false);
        self.body.set_visible(true);
    }
}

/// Owns the engine and choreographs every state change.
pub struct Controller {
    engine: RefCell<Option<Engine<GuardedPointer<WaylandPointer>>>>,
    shared: SharedConfig,
    tray_slot: Rc<RefCell<Option<Tray>>>,
    pill: gtk::Box,
    pill_label: gtk::Label,
    hatched_bar: gtk::Box,
    primary_button: gtk::Button,
    primary_label: gtk::Label,
    locks: Vec<CardLock>,
}

/// Builds the controller and connects the primary button, the engine
/// observer, and the idle relabelling on config changes.
pub fn wire(
    shell: &Shell,
    shared: &SharedConfig,
    tray_slot: Rc<RefCell<Option<Tray>>>,
) -> Rc<Controller> {
    let engine = match WaylandPointer::connect() {
        Ok(pointer) => Some(Engine::new(GuardedPointer::wrap(pointer))),
        Err(error) => {
            eprintln!("peck: pointer emission unavailable: {error}");
            None
        }
    };

    let locks = vec![
        CardLock::new(&shell.action_card, Box::new(fill_action_summary)),
        CardLock::new(&shell.timing_card, Box::new(fill_timing_summary)),
        CardLock::new(&shell.shortcuts_card, Box::new(fill_shortcuts_summary)),
        CardLock::new(&shell.tray_card, Box::new(fill_tray_summary)),
    ];

    let controller = Rc::new(Controller {
        engine: RefCell::new(engine),
        shared: shared.clone(),
        tray_slot,
        pill: shell.status_pill.clone(),
        pill_label: shell.pill_label.clone(),
        hatched_bar: shell.hatched_bar.clone(),
        primary_button: shell.primary_button.clone(),
        primary_label: shell.primary_label.clone(),
        locks,
    });

    // Engine events (worker thread on natural end) marshalled to the main
    // loop; UI-initiated transitions arrive through the same channel.
    let (sender, receiver) = async_channel::unbounded::<RunState>();
    if let Some(engine) = controller.engine.borrow_mut().as_mut() {
        engine.set_observer(move |state| {
            let _ = sender.send_blocking(state);
        });
    }
    {
        let controller = Rc::clone(&controller);
        gtk::glib::MainContext::default().spawn_local(async move {
            while let Ok(state) = receiver.recv().await {
                controller.present(state);
            }
        });
    }

    {
        let controller = Rc::clone(&controller);
        shell
            .primary_button
            .connect_clicked(move |_| controller.toggle());
    }

    // Idle label follows the behaviour: Start clicking / Start holding.
    {
        let controller = Rc::clone(&controller);
        shared.subscribe(move |_| {
            if controller.state() == RunState::Idle {
                controller.present(RunState::Idle);
            }
        });
    }

    controller.present(RunState::Idle);
    controller
}

impl Controller {
    pub fn state(&self) -> RunState {
        self.engine
            .borrow()
            .as_ref()
            .map_or(RunState::Idle, Engine::state)
    }

    pub fn start(&self) {
        let config = self.shared.get();
        if let Some(engine) = self.engine.borrow_mut().as_mut()
            && let Err(error) = engine.start(&config)
        {
            eprintln!("peck: cannot start: {error}");
        }
    }

    pub fn stop(&self) {
        if let Some(engine) = self.engine.borrow_mut().as_mut()
            && let Err(error) = engine.stop()
        {
            eprintln!("peck: cannot stop: {error}");
        }
    }

    pub fn toggle(&self) {
        match self.state() {
            RunState::Idle => self.start(),
            RunState::Active => self.stop(),
        }
    }

    /// Applies the full idle/active presentation.
    fn present(&self, state: RunState) {
        let config = self.shared.get();
        match state {
            RunState::Active => {
                self.pill.remove_css_class("idle");
                self.pill.add_css_class("active");
                self.pill_label.set_text("Active");
                self.hatched_bar.set_visible(true);
                self.primary_button.add_css_class("stop");
                self.primary_label.set_text("Stop clicking");
                self.primary_button
                    .update_property(&[gtk::accessible::Property::Label("Stop clicking")]);
                for lock in &self.locks {
                    lock.lock(&config);
                }
            }
            RunState::Idle => {
                self.pill.remove_css_class("active");
                self.pill.add_css_class("idle");
                self.pill_label.set_text("Idle");
                self.hatched_bar.set_visible(false);
                self.primary_button.remove_css_class("stop");
                let label = match config.behaviour {
                    Behaviour::Repeat => "Start clicking",
                    Behaviour::Hold => "Start holding",
                };
                self.primary_label.set_text(label);
                self.primary_button
                    .update_property(&[gtk::accessible::Property::Label(label)]);
                for lock in &self.locks {
                    lock.unlock();
                }
            }
        }
        if let Some(tray) = self.tray_slot.borrow().as_ref() {
            let interval = match config.behaviour {
                Behaviour::Repeat => Some(config.interval),
                Behaviour::Hold => None,
            };
            tray.set_state(state, interval);
        }
    }
}

fn clear_children(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

fn button_name(button: MouseButton) -> &'static str {
    match button {
        MouseButton::Left => "left",
        MouseButton::Right => "right",
    }
}

fn summary_line(text: &str, classes: &[&str]) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    for class in classes {
        label.add_css_class(class);
    }
    label.set_halign(gtk::Align::Start);
    label.set_xalign(0.0);
    label
}

fn fill_action_summary(summary: &gtk::Box, config: &Config) {
    let button = match config.button {
        MouseButton::Left => "Left",
        MouseButton::Right => "Right",
    };
    let behaviour = match config.behaviour {
        Behaviour::Repeat => "Repeat",
        Behaviour::Hold => "Hold",
    };
    summary.append(&summary_line(
        &format!("{button} · {behaviour}"),
        &["field-label", "mono"],
    ));
}

/// The live readout DESIGN.md specifies: large mono interval, unit,
/// clicks/sec, and what the run is doing.
fn fill_timing_summary(summary: &gtk::Box, config: &Config) {
    match config.behaviour {
        Behaviour::Repeat => {
            let unit = if config.interval.as_millis() < 1000 {
                peck_core::Unit::Millis
            } else {
                peck_core::Unit::Secs
            };
            let value = config.interval.value_in(unit);
            let value_text = if (value - value.round()).abs() < 1e-9 {
                format!("{}", value.round() as u64)
            } else {
                format!("{value:.2}")
            };
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            let big = gtk::Label::new(Some(&value_text));
            big.add_css_class("active-readout");
            let unit_label = gtk::Label::new(Some(unit.label()));
            unit_label.add_css_class("active-readout-unit");
            unit_label.set_valign(gtk::Align::Baseline);
            row.append(&big);
            row.append(&unit_label);
            summary.append(&row);
            let cps = clicks_per_sec_copy(config.interval);
            summary.append(&summary_line(
                cps.strip_prefix("= ").unwrap_or(&cps),
                &["readout"],
            ));
            summary.append(&summary_line(
                &format!(
                    "Pressing and releasing the {} button",
                    button_name(config.button)
                ),
                &["hint"],
            ));
        }
        Behaviour::Hold => {
            summary.append(&summary_line(
                &format!("Holding the {} button", button_name(config.button)),
                &["hint"],
            ));
            let limit = match config.run_limit {
                RunLimit::For(duration) => format!("releases after {}", humanize(duration)),
                RunLimit::UntilStopped => "until stopped".to_owned(),
            };
            summary.append(&summary_line(&limit, &["hint-faint", "mono"]));
        }
    }
    if let RunLimit::For(duration) = config.run_limit
        && config.behaviour == Behaviour::Repeat
    {
        summary.append(&summary_line(
            &format!("stops after {}", humanize(duration)),
            &["hint-faint", "mono"],
        ));
    }
}

fn fill_shortcuts_summary(summary: &gtk::Box, config: &Config) {
    let line = match &config.shortcut {
        ShortcutBinding::Toggle { chord } => chord.clone(),
        ShortcutBinding::Separate { start, stop } => format!("{start} / {stop}"),
    };
    summary.append(&summary_line(&line, &["field-label", "mono"]));
}

fn fill_tray_summary(summary: &gtk::Box, config: &Config) {
    let line = if config.tray.show_icon {
        "Tray icon shown"
    } else {
        "Tray icon hidden"
    };
    summary.append(&summary_line(line, &["field-label"]));
}
