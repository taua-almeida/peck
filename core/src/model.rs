//! Plain domain data: what peck clicks, how, and for how long.

use crate::units::{Duration, Interval};

/// Which physical mouse button peck presses.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum MouseButton {
    #[default]
    Left,
    Right,
}

/// What a run does with the button.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Behaviour {
    /// Press and release on a timer.
    #[default]
    Repeat,
    /// Press once and keep the button held.
    Hold,
}

/// How a run ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RunLimit {
    /// Run until stopped by the user or a shortcut.
    UntilStopped,
    /// Stop automatically after this long.
    For(Duration),
}

/// Whether peck is currently clicking.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum RunState {
    #[default]
    Idle,
    Active,
}

/// Global-shortcut configuration, held as canonical chord strings
/// (`Super + Shift + C`). Parsing, validation, and conflict detection belong
/// to the [`crate::Shortcuts`] implementation (node N5).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ShortcutBinding {
    /// One chord toggles between start and stop.
    Toggle { chord: String },
    /// Separate start and stop chords.
    Separate { start: String, stop: String },
}

impl Default for ShortcutBinding {
    fn default() -> Self {
        Self::Toggle {
            chord: "Super + Shift + C".to_owned(),
        }
    }
}

/// Tray behaviour switches (DESIGN.md, card 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TrayConfig {
    pub show_icon: bool,
    pub close_to_tray: bool,
    pub start_minimized: bool,
}

impl Default for TrayConfig {
    fn default() -> Self {
        Self {
            show_icon: true,
            close_to_tray: true,
            start_minimized: false,
        }
    }
}

/// Everything peck persists and every run reads.
///
/// `interval` and `run_limit` are separate, independent settings — the gap
/// between clicks and the total runtime must never be merged into one field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub button: MouseButton,
    pub behaviour: Behaviour,
    /// Gap between clicks in Repeat mode. Persists across a mode switch.
    pub interval: Interval,
    pub run_limit: RunLimit,
    pub shortcut: ShortcutBinding,
    pub tray: TrayConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            button: MouseButton::default(),
            behaviour: Behaviour::default(),
            interval: Interval::from_millis(100),
            run_limit: RunLimit::UntilStopped,
            shortcut: ShortcutBinding::default(),
            tray: TrayConfig::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_design_spec() {
        let config = Config::default();
        assert_eq!(config.button, MouseButton::Left);
        assert_eq!(config.behaviour, Behaviour::Repeat);
        assert_eq!(config.interval.as_millis(), 100);
        assert_eq!(config.run_limit, RunLimit::UntilStopped);
        assert_eq!(
            config.shortcut,
            ShortcutBinding::Toggle {
                chord: "Super + Shift + C".to_owned()
            }
        );
        assert!(config.tray.show_icon);
        assert!(config.tray.close_to_tray);
        assert!(!config.tray.start_minimized);
        assert_eq!(RunState::default(), RunState::Idle);
    }

    #[test]
    fn run_limit_carries_a_duration() {
        let limit = RunLimit::For(Duration::from_millis(150_000));
        match limit {
            RunLimit::For(d) => assert_eq!(d.as_millis(), 150_000),
            RunLimit::UntilStopped => panic!("expected a limited run"),
        }
    }
}
