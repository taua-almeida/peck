//! Card 2 — Timing (node N10): interval + unit, live clicks/sec readout,
//! and the run limit, in both Repeat and Hold layouts. Switching to Hold
//! removes the interval rows (never disables them); interval and duration
//! persist independently across the switch. Copy is DESIGN.md-exact.

use std::cell::Cell;
use std::rc::Rc;

use gtk::prelude::*;
use gtk4 as gtk;
use peck_core::{Behaviour, Duration, Interval, RunLimit, Unit};

use crate::cards::SharedConfig;
use crate::window::Card;

/// The design's example duration — used when "For a duration" is first
/// chosen with nothing remembered: 2 min 30 s.
const DEFAULT_DURATION_MS: u64 = 150_000;

/// Fills the TIMING card body.
pub fn build(card: &Card, config: &SharedConfig) {
    let initial = config.get();
    let syncing = Rc::new(Cell::new(true));

    // Title-row note, only in Hold: `interval n/a in hold`.
    let title_spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    title_spacer.set_hexpand(true);
    let title_note = gtk::Label::new(Some("interval n/a in hold"));
    title_note.add_css_class("card-title-note");
    card.title_row.append(&title_spacer);
    card.title_row.append(&title_note);

    // Interval row: `Click interval` · spin · `ms | s`.
    let interval_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let interval_label = gtk::Label::new(Some("Click interval"));
    interval_label.add_css_class("field-label");
    let interval_spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    interval_spacer.set_hexpand(true);
    let interval_spin = gtk::SpinButton::with_range(1.0, 3_600_000.0, 1.0);
    interval_spin.set_width_chars(6);
    interval_spin.update_property(&[gtk::accessible::Property::Label("Click interval")]);
    let interval_unit = gtk::DropDown::from_strings(&["ms", "s"]);
    interval_unit.update_property(&[gtk::accessible::Property::Label("Click interval unit")]);
    interval_row.append(&interval_label);
    interval_row.append(&interval_spacer);
    interval_row.append(&interval_spin);
    interval_row.append(&interval_unit);

    // Derived readout: `= 10 clicks / sec` · `· min 1 ms`.
    let readout_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let readout = gtk::Label::new(None);
    readout.add_css_class("readout");
    let readout_note = gtk::Label::new(Some("· min 1 ms"));
    readout_note.add_css_class("readout-note");
    readout_row.append(&readout);
    readout_row.append(&readout_note);

    let divider = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    divider.add_css_class("divider");

    // Run limit: `Keep clicking` + segmented control.
    let keep_label = gtk::Label::new(Some("Keep clicking"));
    keep_label.add_css_class("field-label");
    keep_label.set_halign(gtk::Align::Start);

    let limit_track = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    limit_track.add_css_class("segmented");
    let until_segment = gtk::ToggleButton::with_label("Until stopped");
    let for_segment = gtk::ToggleButton::with_label("For a duration");
    for segment in [&until_segment, &for_segment] {
        segment.add_css_class("segment");
        segment.set_hexpand(true);
    }
    for_segment.set_group(Some(&until_segment));
    limit_track.append(&until_segment);
    limit_track.append(&for_segment);

    // Duration row, revealed by "For a duration".
    let duration_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let duration_label = gtk::Label::new(Some("Duration"));
    duration_label.add_css_class("field-label");
    let duration_spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    duration_spacer.set_hexpand(true);
    let duration_spin = gtk::SpinButton::with_range(1.0, 3_600_000.0, 1.0);
    duration_spin.set_width_chars(6);
    duration_spin.update_property(&[gtk::accessible::Property::Label("Duration")]);
    let duration_unit = gtk::DropDown::from_strings(&["ms", "s", "min"]);
    duration_unit.update_property(&[gtk::accessible::Property::Label("Duration unit")]);
    duration_row.append(&duration_label);
    duration_row.append(&duration_spacer);
    duration_row.append(&duration_spin);
    duration_row.append(&duration_unit);

    // Hold's derived readout: `= releases after 2 min 30 s`.
    let hold_readout = gtk::Label::new(None);
    hold_readout.add_css_class("readout");
    hold_readout.set_halign(gtk::Align::Start);

    for widget in [&interval_row, &readout_row, &divider] {
        card.body.append(widget);
    }
    card.body.append(&keep_label);
    card.body.append(&limit_track);
    card.body.append(&duration_row);
    card.body.append(&hold_readout);

    // The duration remembered across limit-mode switches (in-session).
    let remembered_duration = Rc::new(Cell::new(match initial.run_limit {
        RunLimit::For(duration) => duration,
        RunLimit::UntilStopped => Duration::from_millis(DEFAULT_DURATION_MS),
    }));

    let interval_unit_state = Rc::new(Cell::new(natural_interval_unit(initial.interval)));
    let duration_unit_state = Rc::new(Cell::new(natural_duration_unit(remembered_duration.get())));

    // -- handlers ---------------------------------------------------------
    {
        let config = config.clone();
        let syncing = Rc::clone(&syncing);
        let unit = Rc::clone(&interval_unit_state);
        interval_spin.connect_value_changed(move |spin| {
            if !syncing.get() {
                let interval = Interval::from_value(spin.value(), unit.get());
                config.update(|c| c.interval = interval);
            }
        });
    }
    {
        let config = config.clone();
        let syncing = Rc::clone(&syncing);
        let unit = Rc::clone(&interval_unit_state);
        interval_unit.connect_selected_notify(move |dropdown| {
            if !syncing.get() {
                unit.set(interval_unit_from_index(dropdown.selected()));
                // Same interval, new display unit; re-sync the widgets.
                config.update(|_| {});
            }
        });
    }
    {
        let config = config.clone();
        let syncing = Rc::clone(&syncing);
        until_segment.connect_toggled(move |segment| {
            if segment.is_active() && !syncing.get() {
                config.update(|c| c.run_limit = RunLimit::UntilStopped);
            }
        });
    }
    {
        let config = config.clone();
        let syncing = Rc::clone(&syncing);
        let remembered = Rc::clone(&remembered_duration);
        for_segment.connect_toggled(move |segment| {
            if segment.is_active() && !syncing.get() {
                let duration = remembered.get();
                config.update(|c| c.run_limit = RunLimit::For(duration));
            }
        });
    }
    {
        let config = config.clone();
        let syncing = Rc::clone(&syncing);
        let unit = Rc::clone(&duration_unit_state);
        let remembered = Rc::clone(&remembered_duration);
        duration_spin.connect_value_changed(move |spin| {
            if !syncing.get() {
                let duration = Duration::from_value(spin.value(), unit.get());
                remembered.set(duration);
                config.update(|c| {
                    if matches!(c.run_limit, RunLimit::For(_)) {
                        c.run_limit = RunLimit::For(duration);
                    }
                });
            }
        });
    }
    {
        let config = config.clone();
        let syncing = Rc::clone(&syncing);
        let unit = Rc::clone(&duration_unit_state);
        duration_unit.connect_selected_notify(move |dropdown| {
            if !syncing.get() {
                unit.set(duration_unit_from_index(dropdown.selected()));
                config.update(|_| {});
            }
        });
    }

    // -- one refresh path for every state change --------------------------
    let refresh = {
        let syncing = Rc::clone(&syncing);
        let interval_unit_state = Rc::clone(&interval_unit_state);
        let duration_unit_state = Rc::clone(&duration_unit_state);
        let remembered_duration = Rc::clone(&remembered_duration);
        move |snapshot: &peck_core::Config| {
            syncing.set(true);
            let repeat = snapshot.behaviour == Behaviour::Repeat;

            interval_row.set_visible(repeat);
            readout_row.set_visible(repeat);
            divider.set_visible(repeat);
            keep_label.set_visible(repeat);
            title_note.set_visible(!repeat);

            until_segment.set_label(if repeat {
                "Until stopped"
            } else {
                "Hold until stopped"
            });
            for_segment.set_label(if repeat {
                "For a duration"
            } else {
                "Hold for a duration"
            });

            let unit = interval_unit_state.get();
            configure_spin(&interval_spin, unit, false);
            interval_unit.set_selected(interval_unit_index(unit));
            interval_spin.set_value(snapshot.interval.value_in(unit));
            readout.set_text(&clicks_per_sec_copy(snapshot.interval));

            let limited = matches!(snapshot.run_limit, RunLimit::For(_));
            if let RunLimit::For(duration) = snapshot.run_limit {
                remembered_duration.set(duration);
            }
            until_segment.set_active(!limited);
            for_segment.set_active(limited);
            duration_row.set_visible(limited);
            hold_readout.set_visible(!repeat && limited);

            let duration = remembered_duration.get();
            let d_unit = duration_unit_state.get();
            configure_spin(&duration_spin, d_unit, true);
            duration_unit.set_selected(duration_unit_index(d_unit));
            duration_spin.set_value(duration.value_in(d_unit));
            hold_readout.set_text(&releases_after_copy(duration));

            syncing.set(false);
        }
    };
    refresh(&initial);
    config.subscribe(refresh);
}

/// Spin ranges/steps per display unit. `coarse` marks the duration spin,
/// whose smallest useful step is bigger.
fn configure_spin(spin: &gtk::SpinButton, unit: Unit, coarse: bool) {
    match unit {
        Unit::Millis => {
            spin.set_digits(0);
            spin.set_range(1.0, 3_600_000.0);
            spin.set_increments(if coarse { 50.0 } else { 1.0 }, 100.0);
        }
        Unit::Secs => {
            spin.set_digits(2);
            spin.set_range(0.01, 3_600.0);
            spin.set_increments(0.1, 1.0);
        }
        Unit::Mins => {
            spin.set_digits(1);
            spin.set_range(0.1, 600.0);
            spin.set_increments(0.5, 1.0);
        }
    }
}

fn natural_interval_unit(interval: Interval) -> Unit {
    if interval.as_millis() < 1000 {
        Unit::Millis
    } else {
        Unit::Secs
    }
}

fn natural_duration_unit(duration: Duration) -> Unit {
    let ms = duration.as_millis();
    if ms >= 60_000 {
        Unit::Mins
    } else if ms >= 1000 {
        Unit::Secs
    } else {
        Unit::Millis
    }
}

fn interval_unit_index(unit: Unit) -> u32 {
    match unit {
        Unit::Millis => 0,
        _ => 1,
    }
}

fn interval_unit_from_index(index: u32) -> Unit {
    if index == 0 { Unit::Millis } else { Unit::Secs }
}

fn duration_unit_index(unit: Unit) -> u32 {
    match unit {
        Unit::Millis => 0,
        Unit::Secs => 1,
        Unit::Mins => 2,
    }
}

fn duration_unit_from_index(index: u32) -> Unit {
    match index {
        0 => Unit::Millis,
        1 => Unit::Secs,
        _ => Unit::Mins,
    }
}

/// `= 10 clicks / sec` — whole numbers stay whole, everything else gets
/// one decimal (two below one click per second).
pub(crate) fn clicks_per_sec_copy(interval: Interval) -> String {
    let cps = interval.clicks_per_sec();
    let value = if cps >= 1.0 {
        if (cps - cps.round()).abs() < 0.05 {
            format!("{}", cps.round() as u64)
        } else {
            format!("{cps:.1}")
        }
    } else {
        format!("{cps:.2}")
    };
    format!("= {value} clicks / sec")
}

/// `= releases after 2 min 30 s`.
fn releases_after_copy(duration: Duration) -> String {
    format!("= releases after {}", humanize(duration))
}

pub(crate) fn humanize(duration: Duration) -> String {
    let total_ms = duration.as_millis();
    if total_ms < 1000 {
        return format!("{total_ms} ms");
    }
    let total_secs = total_ms / 1000;
    let leftover_ms = total_ms % 1000;
    let minutes = total_secs / 60;
    let seconds = total_secs % 60;
    let mut parts = Vec::new();
    if minutes > 0 {
        parts.push(format!("{minutes} min"));
    }
    if seconds > 0 && leftover_ms == 0 {
        parts.push(format!("{seconds} s"));
    } else if leftover_ms > 0 {
        let secs = seconds as f64 + leftover_ms as f64 / 1000.0;
        parts.push(format!("{secs:.1} s"));
    }
    if parts.is_empty() {
        parts.push(format!("{minutes} min"));
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_per_sec_matches_the_design_example() {
        assert_eq!(
            clicks_per_sec_copy(Interval::from_millis(100)),
            "= 10 clicks / sec"
        );
        assert_eq!(
            clicks_per_sec_copy(Interval::from_millis(1)),
            "= 1000 clicks / sec"
        );
        assert_eq!(
            clicks_per_sec_copy(Interval::from_millis(3)),
            "= 333.3 clicks / sec"
        );
        assert_eq!(
            clicks_per_sec_copy(Interval::from_millis(2500)),
            "= 0.40 clicks / sec"
        );
    }

    #[test]
    fn releases_after_matches_the_design_example() {
        assert_eq!(
            releases_after_copy(Duration::from_millis(150_000)),
            "= releases after 2 min 30 s"
        );
        assert_eq!(
            releases_after_copy(Duration::from_millis(5_000)),
            "= releases after 5 s"
        );
        assert_eq!(
            releases_after_copy(Duration::from_millis(500)),
            "= releases after 500 ms"
        );
        assert_eq!(
            releases_after_copy(Duration::from_millis(120_000)),
            "= releases after 2 min"
        );
        assert_eq!(
            releases_after_copy(Duration::from_millis(90_500)),
            "= releases after 1 min 30.5 s"
        );
    }

    #[test]
    fn natural_units_follow_magnitude() {
        assert_eq!(
            natural_interval_unit(Interval::from_millis(100)),
            Unit::Millis
        );
        assert_eq!(
            natural_interval_unit(Interval::from_millis(2500)),
            Unit::Secs
        );
        assert_eq!(
            natural_duration_unit(Duration::from_millis(150_000)),
            Unit::Mins
        );
        assert_eq!(
            natural_duration_unit(Duration::from_millis(5000)),
            Unit::Secs
        );
        assert_eq!(
            natural_duration_unit(Duration::from_millis(900)),
            Unit::Millis
        );
    }
}
