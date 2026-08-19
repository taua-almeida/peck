//! Loading and saving [`Config`] as TOML at
//! `$XDG_CONFIG_HOME/peck/config.toml` (node N6).
//!
//! Reading never fails: a missing, unreadable, or malformed file — or any
//! individual key of the wrong shape — falls back to defaults, key by key.
//! Writing is atomic (temp file + rename) and merges into whatever the
//! file already holds, so keys peck does not know about are preserved.

use std::path::{Path, PathBuf};

use toml::{Table, Value};

use crate::{Behaviour, Config, Duration, Interval, MouseButton, RunLimit, ShortcutBinding};

/// Errors from saving. Loading is infallible by design.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("cannot write config file: {0}")]
    Io(#[from] std::io::Error),
    #[error("cannot serialize config: {0}")]
    Serialize(#[from] toml::ser::Error),
}

/// `$XDG_CONFIG_HOME/peck/config.toml`, falling back to
/// `~/.config/peck/config.toml`.
pub fn default_path() -> PathBuf {
    config_dir_from(
        std::env::var_os("XDG_CONFIG_HOME"),
        std::env::var_os("HOME"),
    )
    .join("peck")
    .join("config.toml")
}

fn config_dir_from(
    xdg_config_home: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> PathBuf {
    match xdg_config_home {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => match home {
            Some(home) if !home.is_empty() => PathBuf::from(home).join(".config"),
            _ => PathBuf::from(".config"),
        },
    }
}

/// Loads the config at `path`. Anything wrong yields defaults for the
/// affected keys; nothing panics, nothing errors.
pub fn load(path: &Path) -> Config {
    config_from_table(&read_table(path))
}

/// Saves `config` to `path` atomically, preserving unknown keys already in
/// the file. Creates the parent directory when missing.
pub fn save(path: &Path, config: &Config) -> Result<(), ConfigError> {
    let mut table = read_table(path);
    write_config_into(&mut table, config);
    let rendered = toml::to_string_pretty(&Value::Table(table))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temp = path.with_extension("toml.tmp");
    std::fs::write(&temp, rendered)?;
    std::fs::rename(&temp, path)?;
    Ok(())
}

/// The file's current table; empty on any problem.
fn read_table(path: &Path) -> Table {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| text.parse::<Table>().ok())
        .unwrap_or_default()
}

fn str_key<'t>(table: &'t Table, key: &str) -> Option<&'t str> {
    table.get(key).and_then(Value::as_str)
}

fn ms_key(table: &Table, key: &str) -> Option<u64> {
    table
        .get(key)
        .and_then(Value::as_integer)
        .and_then(|ms| u64::try_from(ms).ok())
}

fn bool_key(table: &Table, key: &str) -> Option<bool> {
    table.get(key).and_then(Value::as_bool)
}

fn sub_table<'t>(table: &'t Table, key: &str) -> Option<&'t Table> {
    table.get(key).and_then(Value::as_table)
}

fn config_from_table(table: &Table) -> Config {
    let defaults = Config::default();
    let button = match str_key(table, "button") {
        Some("right") => MouseButton::Right,
        Some("left") => MouseButton::Left,
        _ => defaults.button,
    };
    let behaviour = match str_key(table, "behaviour") {
        Some("hold") => Behaviour::Hold,
        Some("repeat") => Behaviour::Repeat,
        _ => defaults.behaviour,
    };
    let interval = ms_key(table, "interval_ms")
        .map(Interval::from_millis)
        .unwrap_or(defaults.interval);
    // The duration persists independently of whether a limit is active
    // (DESIGN.md: interval and duration are independent settings).
    let duration = ms_key(table, "duration_ms")
        .map(Duration::from_millis)
        .unwrap_or_else(|| Duration::from_millis(150_000));
    let run_limit = match str_key(table, "limit") {
        Some("for-duration") => RunLimit::For(duration),
        Some("until-stopped") => RunLimit::UntilStopped,
        _ => defaults.run_limit,
    };
    let shortcut = shortcut_from_table(table).unwrap_or(defaults.shortcut);
    let mut tray = defaults.tray;
    if let Some(section) = sub_table(table, "tray") {
        tray.show_icon = bool_key(section, "show_icon").unwrap_or(tray.show_icon);
        tray.close_to_tray = bool_key(section, "close_to_tray").unwrap_or(tray.close_to_tray);
        tray.start_minimized = bool_key(section, "start_minimized").unwrap_or(tray.start_minimized);
    }
    Config {
        button,
        behaviour,
        interval,
        run_limit,
        shortcut,
        tray,
    }
}

fn shortcut_from_table(table: &Table) -> Option<ShortcutBinding> {
    let section = sub_table(table, "shortcut")?;
    match str_key(section, "mode") {
        Some("separate") => {
            let start = str_key(section, "start")?;
            let stop = str_key(section, "stop")?;
            Some(ShortcutBinding::Separate {
                start: start.to_owned(),
                stop: stop.to_owned(),
            })
        }
        Some("toggle") => Some(ShortcutBinding::Toggle {
            chord: str_key(section, "toggle")?.to_owned(),
        }),
        _ => None,
    }
}

/// Sets every key peck owns, leaving everything else in `table` alone.
fn write_config_into(table: &mut Table, config: &Config) {
    let button = match config.button {
        MouseButton::Left => "left",
        MouseButton::Right => "right",
    };
    table.insert("button".into(), Value::String(button.into()));
    let behaviour = match config.behaviour {
        Behaviour::Repeat => "repeat",
        Behaviour::Hold => "hold",
    };
    table.insert("behaviour".into(), Value::String(behaviour.into()));
    table.insert(
        "interval_ms".into(),
        Value::Integer(i64::try_from(config.interval.as_millis()).unwrap_or(i64::MAX)),
    );
    let limit = match config.run_limit {
        RunLimit::UntilStopped => "until-stopped",
        RunLimit::For(_) => "for-duration",
    };
    table.insert("limit".into(), Value::String(limit.into()));
    if let RunLimit::For(duration) = config.run_limit {
        table.insert(
            "duration_ms".into(),
            Value::Integer(i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)),
        );
    }
    let mut shortcut = existing_sub_table(table, "shortcut");
    match &config.shortcut {
        ShortcutBinding::Toggle { chord } => {
            shortcut.insert("mode".into(), Value::String("toggle".into()));
            shortcut.insert("toggle".into(), Value::String(chord.clone()));
        }
        ShortcutBinding::Separate { start, stop } => {
            shortcut.insert("mode".into(), Value::String("separate".into()));
            shortcut.insert("start".into(), Value::String(start.clone()));
            shortcut.insert("stop".into(), Value::String(stop.clone()));
        }
    }
    table.insert("shortcut".into(), Value::Table(shortcut));
    let mut tray = existing_sub_table(table, "tray");
    tray.insert("show_icon".into(), Value::Boolean(config.tray.show_icon));
    tray.insert(
        "close_to_tray".into(),
        Value::Boolean(config.tray.close_to_tray),
    );
    tray.insert(
        "start_minimized".into(),
        Value::Boolean(config.tray.start_minimized),
    );
    table.insert("tray".into(), Value::Table(tray));
}

/// A copy of the sub-table at `key` (unknown keys included), or a fresh one.
fn existing_sub_table(table: &Table, key: &str) -> Table {
    match table.get(key) {
        Some(Value::Table(sub)) => sub.clone(),
        _ => Table::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TrayConfig;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A unique scratch path per test; no extra dev-dependencies needed.
    fn scratch_path(name: &str) -> PathBuf {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        std::env::temp_dir()
            .join(format!("peck-config-test-{}-{n}", std::process::id()))
            .join(name)
            .join("config.toml")
    }

    fn sample_config() -> Config {
        Config {
            button: MouseButton::Right,
            behaviour: Behaviour::Hold,
            interval: Interval::from_millis(250),
            run_limit: RunLimit::For(Duration::from_millis(150_000)),
            shortcut: ShortcutBinding::Separate {
                start: "Super + F9".to_owned(),
                stop: "Super + F10".to_owned(),
            },
            tray: TrayConfig {
                show_icon: false,
                close_to_tray: false,
                start_minimized: true,
            },
        }
    }

    #[test]
    fn round_trip_preserves_every_field() {
        let path = scratch_path("round-trip");
        let config = sample_config();
        save(&path, &config).unwrap();
        assert_eq!(load(&path), config);
    }

    #[test]
    fn missing_file_yields_defaults() {
        assert_eq!(
            load(Path::new("/nonexistent/peck/config.toml")),
            Config::default()
        );
    }

    #[test]
    fn corrupt_file_yields_defaults_and_recovers_on_save() {
        let path = scratch_path("corrupt");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "not = [ valid toml ±±±").unwrap();
        assert_eq!(load(&path), Config::default());
        save(&path, &sample_config()).unwrap();
        assert_eq!(load(&path), sample_config());
    }

    #[test]
    fn wrong_typed_keys_fall_back_individually() {
        let path = scratch_path("wrong-types");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            "button = \"right\"\ninterval_ms = \"fast\"\nlimit = 7\n",
        )
        .unwrap();
        let loaded = load(&path);
        assert_eq!(loaded.button, MouseButton::Right);
        assert_eq!(loaded.interval, Config::default().interval);
        assert_eq!(loaded.run_limit, RunLimit::UntilStopped);
    }

    #[test]
    fn zero_interval_on_disk_clamps_to_one_millisecond() {
        let path = scratch_path("clamp");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "interval_ms = 0\n").unwrap();
        assert_eq!(load(&path).interval, Interval::MIN);
    }

    #[test]
    fn unknown_keys_survive_a_load_save_cycle() {
        let path = scratch_path("unknown-keys");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            "future_key = \"kept\"\nbutton = \"right\"\n\n[tray]\nshow_icon = false\ncustom = 42\n\n[somebody_elses_section]\nx = 1\n",
        )
        .unwrap();
        let loaded = load(&path);
        save(&path, &loaded).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("future_key = \"kept\""), "{text}");
        assert!(text.contains("custom = 42"), "{text}");
        assert!(text.contains("[somebody_elses_section]"), "{text}");
        assert_eq!(load(&path).button, MouseButton::Right);
        assert!(!load(&path).tray.show_icon);
    }

    #[test]
    fn save_leaves_no_temp_file_behind() {
        let path = scratch_path("atomic");
        save(&path, &Config::default()).unwrap();
        assert!(path.exists());
        assert!(!path.with_extension("toml.tmp").exists());
    }

    #[test]
    fn duration_persists_while_limit_is_until_stopped() {
        let path = scratch_path("duration-persists");
        save(&path, &sample_config()).unwrap();
        let mut config = load(&path);
        config.run_limit = RunLimit::UntilStopped;
        save(&path, &config).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("duration_ms = 150000"), "{text}");
        let mut back = load(&path);
        assert_eq!(back.run_limit, RunLimit::UntilStopped);
        back.run_limit = RunLimit::For(Duration::from_millis(150_000));
        save(&path, &back).unwrap();
        assert_eq!(
            load(&path).run_limit,
            RunLimit::For(Duration::from_millis(150_000))
        );
    }

    #[test]
    fn separate_shortcuts_round_trip_and_partial_sections_default() {
        let path = scratch_path("shortcuts");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            "[shortcut]\nmode = \"separate\"\nstart = \"Super + F9\"\n",
        )
        .unwrap();
        // stop chord missing -> whole section falls back to the default.
        assert_eq!(load(&path).shortcut, ShortcutBinding::default());
    }

    #[test]
    fn default_path_prefers_xdg_config_home() {
        assert_eq!(
            config_dir_from(Some("/xdg".into()), Some("/home/u".into())),
            PathBuf::from("/xdg")
        );
        assert_eq!(
            config_dir_from(None, Some("/home/u".into())),
            PathBuf::from("/home/u/.config")
        );
        assert_eq!(
            config_dir_from(Some("".into()), Some("/home/u".into())),
            PathBuf::from("/home/u/.config")
        );
        assert_eq!(config_dir_from(None, None), PathBuf::from(".config"));
    }
}
