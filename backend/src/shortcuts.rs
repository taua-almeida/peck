//! Global-shortcut binding on Hyprland, the route chosen in ADR-002:
//! `keyword bind`/`keyword unbind` over the compositor IPC socket, with
//! truthful conflict detection against `j/binds`.
//!
//! The service upholds the shortcuts-card contract: a conflict is
//! reported with its owner's name, and the previously working binding
//! stays bound until a valid one replaces it (new binds are added before
//! old ones are removed, and a partial failure rolls back the additions).
//! Modifier-less chords are allowed — the recorder UI warns and asks for
//! confirmation before applying one, since a bare key is grabbed globally.

use std::fmt;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;

use peck_core::{ShortcutBinding, Shortcuts};

/// Errors from the shortcut service. The red conflict row in the
/// shortcuts card is exactly [`ShortcutError::Conflict`]; its `Display`
/// output is the card copy, verbatim.
#[derive(Debug, thiserror::Error)]
pub enum ShortcutError {
    /// The shortcuts card's red conflict row.
    #[error(
        "`{chord}` is already bound in Hyprland (`{owner}`). Record another combo, or keep the previous one."
    )]
    Conflict { chord: String, owner: String },
    #[error("cannot parse shortcut {input:?}")]
    InvalidChord { input: String },
    #[error("Hyprland IPC unavailable: {0}")]
    Ipc(#[from] std::io::Error),
}

/// Modifier set of a chord. Canonical display order is
/// Super, Ctrl, Alt, Shift.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Mods {
    pub sup: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl Mods {
    pub fn any(self) -> bool {
        self.sup || self.ctrl || self.alt || self.shift
    }

    /// The X11-style mask Hyprland reports in `j/binds`
    /// (verified live in ADR-002: `SUPER+SHIFT` = 65).
    pub fn x11_mask(self) -> u32 {
        (u32::from(self.shift))
            | (u32::from(self.ctrl) << 2)
            | (u32::from(self.alt) << 3)
            | (u32::from(self.sup) << 6)
    }

    /// The modifier field of a Hyprland bind line, e.g. `SUPER SHIFT`.
    fn hyprland_field(self) -> String {
        let mut parts = Vec::new();
        if self.sup {
            parts.push("SUPER");
        }
        if self.ctrl {
            parts.push("CTRL");
        }
        if self.alt {
            parts.push("ALT");
        }
        if self.shift {
            parts.push("SHIFT");
        }
        parts.join(" ")
    }
}

/// A parsed key chord. `Display` renders the canonical form the whole app
/// shows: `Super + Shift + C`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Chord {
    pub mods: Mods,
    pub key: String,
}

impl Chord {
    /// Parses a chord from its display form (`Super + Shift + C`, any
    /// casing, any modifier order). Bare keys parse and bind; the
    /// recorder warns about them before applying (see [`Chord::is_bare`]).
    pub fn parse(input: &str) -> Result<Self, ShortcutError> {
        let mut mods = Mods::default();
        let mut key: Option<String> = None;
        for part in input.split('+').map(str::trim) {
            if part.is_empty() {
                return Err(ShortcutError::InvalidChord {
                    input: input.to_owned(),
                });
            }
            match part.to_ascii_lowercase().as_str() {
                "super" | "win" | "logo" | "mod4" => mods.sup = true,
                "ctrl" | "control" => mods.ctrl = true,
                "alt" | "mod1" => mods.alt = true,
                "shift" => mods.shift = true,
                _ => {
                    if key.is_some() {
                        return Err(ShortcutError::InvalidChord {
                            input: input.to_owned(),
                        });
                    }
                    key = Some(canonical_key(part));
                }
            }
        }
        match key {
            Some(key) => Ok(Self { mods, key }),
            None => Err(ShortcutError::InvalidChord {
                input: input.to_owned(),
            }),
        }
    }

    /// True when the chord has no modifier — bindable, but it grabs the
    /// key globally, so the recorder warns before applying one.
    pub fn is_bare(&self) -> bool {
        !self.mods.any()
    }
}

impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.mods.sup {
            write!(f, "Super + ")?;
        }
        if self.mods.ctrl {
            write!(f, "Ctrl + ")?;
        }
        if self.mods.alt {
            write!(f, "Alt + ")?;
        }
        if self.mods.shift {
            write!(f, "Shift + ")?;
        }
        write!(f, "{}", self.key)
    }
}

/// Canonical key spelling: letters upper-cased, named keys capitalised
/// (`space` → `Space`, `f9` → `F9`).
fn canonical_key(raw: &str) -> String {
    let mut chars = raw.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// An existing bind as Hyprland reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostBind {
    pub modmask: u32,
    pub key: String,
    pub dispatcher: String,
    pub arg: String,
}

impl HostBind {
    /// The owner name shown in the conflict row: dispatcher plus argument,
    /// e.g. `killactive` or `exec omarchy-menu`.
    pub fn owner(&self) -> String {
        format!("{} {}", self.dispatcher, self.arg)
            .trim()
            .to_owned()
    }
}

/// What the service needs from the compositor. Implemented by
/// [`HyprlandHost`] for real use and by mocks in tests.
pub trait BindHost {
    fn list(&mut self) -> Result<Vec<HostBind>, ShortcutError>;
    fn bind(&mut self, chord: &Chord, command: &str) -> Result<(), ShortcutError>;
    fn unbind(&mut self, chord: &Chord) -> Result<(), ShortcutError>;
}

/// Talks to the Hyprland IPC socket
/// (`$XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE/.socket.sock`).
pub struct HyprlandHost;

impl HyprlandHost {
    fn request(&self, command: &str) -> Result<String, ShortcutError> {
        let runtime = std::env::var("XDG_RUNTIME_DIR")
            .map_err(|_| std::io::Error::other("XDG_RUNTIME_DIR is not set"))?;
        let signature = std::env::var("HYPRLAND_INSTANCE_SIGNATURE")
            .map_err(|_| std::io::Error::other("not running under Hyprland"))?;
        let path = format!("{runtime}/hypr/{signature}/.socket.sock");
        let mut stream = UnixStream::connect(path).map_err(ShortcutError::Ipc)?;
        stream
            .write_all(command.as_bytes())
            .map_err(ShortcutError::Ipc)?;
        let mut reply = String::new();
        stream
            .read_to_string(&mut reply)
            .map_err(ShortcutError::Ipc)?;
        Ok(reply)
    }

    fn keyword(&self, keyword: &str) -> Result<(), ShortcutError> {
        let reply = self.request(&format!("keyword {keyword}"))?;
        if reply.trim() == "ok" {
            Ok(())
        } else {
            Err(ShortcutError::Ipc(std::io::Error::other(format!(
                "hyprland rejected `keyword {keyword}`: {}",
                reply.trim()
            ))))
        }
    }
}

impl BindHost for HyprlandHost {
    fn list(&mut self) -> Result<Vec<HostBind>, ShortcutError> {
        let reply = self.request("j/binds")?;
        let parsed: serde_json::Value = serde_json::from_str(&reply)
            .map_err(|e| std::io::Error::other(format!("bad j/binds reply: {e}")))?;
        let items = parsed
            .as_array()
            .ok_or_else(|| std::io::Error::other("j/binds reply is not an array"))?;
        Ok(items
            .iter()
            .map(|bind| HostBind {
                modmask: u32::try_from(bind["modmask"].as_u64().unwrap_or(0)).unwrap_or(0),
                key: bind["key"].as_str().unwrap_or("").to_owned(),
                dispatcher: bind["dispatcher"].as_str().unwrap_or("").to_owned(),
                arg: bind["arg"].as_str().unwrap_or("").to_owned(),
            })
            .collect())
    }

    fn bind(&mut self, chord: &Chord, command: &str) -> Result<(), ShortcutError> {
        self.keyword(&format!(
            "bind {}, {}, exec, {}",
            chord.mods.hyprland_field(),
            chord.key,
            command
        ))
    }

    fn unbind(&mut self, chord: &Chord) -> Result<(), ShortcutError> {
        self.keyword(&format!(
            "unbind {}, {}",
            chord.mods.hyprland_field(),
            chord.key
        ))
    }
}

/// The commands a triggered chord runs (ADR-002: a session-bus call into
/// the running peck).
#[derive(Debug, Clone)]
pub struct Commands {
    pub toggle: String,
    pub start: String,
    pub stop: String,
}

impl Commands {
    fn is_ours(&self, bind: &HostBind) -> bool {
        bind.dispatcher == "exec"
            && (bind.arg == self.toggle || bind.arg == self.start || bind.arg == self.stop)
    }
}

/// Bind/rebind/release of peck's global shortcuts.
pub struct ShortcutService<H: BindHost> {
    host: H,
    commands: Commands,
    applied: Vec<(Chord, String)>,
}

impl<H: BindHost> ShortcutService<H> {
    pub fn new(host: H, commands: Commands) -> Self {
        Self {
            host,
            commands,
            applied: Vec::new(),
        }
    }

    /// The chord/command pairs `binding` asks for, parsed and validated.
    fn desired(&self, binding: &ShortcutBinding) -> Result<Vec<(Chord, String)>, ShortcutError> {
        let pairs = match binding {
            ShortcutBinding::Toggle { chord } => {
                vec![(Chord::parse(chord)?, self.commands.toggle.clone())]
            }
            ShortcutBinding::Separate { start, stop } => vec![
                (Chord::parse(start)?, self.commands.start.clone()),
                (Chord::parse(stop)?, self.commands.stop.clone()),
            ],
        };
        if pairs.len() == 2 && pairs[0].0 == pairs[1].0 {
            return Err(ShortcutError::Conflict {
                chord: pairs[1].0.to_string(),
                owner: "peck".to_owned(),
            });
        }
        Ok(pairs)
    }

    /// Errors if `chord` is already taken by something that is not peck.
    fn check_conflicts(&mut self, chord: &Chord) -> Result<(), ShortcutError> {
        let mask = chord.mods.x11_mask();
        for bind in self.host.list()? {
            if bind.modmask == mask
                && bind.key.eq_ignore_ascii_case(&chord.key)
                && !self.commands.is_ours(&bind)
            {
                return Err(ShortcutError::Conflict {
                    chord: chord.to_string(),
                    owner: bind.owner(),
                });
            }
        }
        Ok(())
    }

    /// Re-applies the current binding after a compositor config reload
    /// (ADR-002: `keyword` binds do not survive one). Only missing binds
    /// are added, so calling it redundantly cannot double-bind.
    pub fn reapply(&mut self) -> Result<(), ShortcutError> {
        let existing = self.host.list()?;
        for (chord, command) in self.applied.clone() {
            let present = existing.iter().any(|bind| {
                bind.modmask == chord.mods.x11_mask()
                    && bind.key.eq_ignore_ascii_case(&chord.key)
                    && bind.dispatcher == "exec"
                    && bind.arg == command
            });
            if !present {
                self.host.bind(&chord, &command)?;
            }
        }
        Ok(())
    }

    fn apply_binding(&mut self, binding: &ShortcutBinding) -> Result<(), ShortcutError> {
        let desired = self.desired(binding)?;
        for (chord, _) in &desired {
            if !self.applied.iter().any(|(applied, _)| applied == chord) {
                self.check_conflicts(chord)?;
            }
        }
        // Add first, remove after: the working binding survives any failure.
        // An identical bind already on the host (left by a previous peck
        // process that could not clean up) is adopted, not duplicated.
        let existing = self.host.list()?;
        let mut added: Vec<Chord> = Vec::new();
        for (chord, command) in &desired {
            if self
                .applied
                .iter()
                .any(|pair| pair == &(chord.clone(), command.clone()))
            {
                continue;
            }
            let already_on_host = existing.iter().any(|bind| {
                bind.modmask == chord.mods.x11_mask()
                    && bind.key.eq_ignore_ascii_case(&chord.key)
                    && bind.dispatcher == "exec"
                    && bind.arg == *command
            });
            if already_on_host {
                continue;
            }
            if let Err(error) = self.host.bind(chord, command) {
                for chord in &added {
                    let _ = self.host.unbind(chord);
                }
                return Err(error);
            }
            added.push(chord.clone());
        }
        let keep: Vec<Chord> = desired.iter().map(|(chord, _)| chord.clone()).collect();
        for (chord, _) in std::mem::take(&mut self.applied) {
            if !keep.contains(&chord) {
                self.host.unbind(&chord)?;
            }
        }
        self.applied = desired;
        Ok(())
    }

    fn clear_all(&mut self) -> Result<(), ShortcutError> {
        for (chord, _) in std::mem::take(&mut self.applied) {
            self.host.unbind(&chord)?;
        }
        Ok(())
    }
}

impl<H: BindHost> Shortcuts for ShortcutService<H> {
    type Error = ShortcutError;

    fn apply(&mut self, binding: &ShortcutBinding) -> Result<(), Self::Error> {
        self.apply_binding(binding)
    }

    fn clear(&mut self) -> Result<(), Self::Error> {
        self.clear_all()
    }
}

impl<H: BindHost> Drop for ShortcutService<H> {
    fn drop(&mut self) {
        let _ = self.clear_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn commands() -> Commands {
        Commands {
            toggle: "busctl-toggle".to_owned(),
            start: "busctl-start".to_owned(),
            stop: "busctl-stop".to_owned(),
        }
    }

    #[derive(Default)]
    struct MockState {
        binds: Vec<HostBind>,
        fail_bind_on: Option<String>,
    }

    #[derive(Clone, Default)]
    struct MockHost(Arc<Mutex<MockState>>);

    impl MockHost {
        fn with_existing(binds: Vec<HostBind>) -> Self {
            let host = Self::default();
            host.0.lock().unwrap().binds = binds;
            host
        }

        fn bound_keys(&self) -> Vec<(u32, String, String)> {
            self.0
                .lock()
                .unwrap()
                .binds
                .iter()
                .map(|b| (b.modmask, b.key.clone(), b.arg.clone()))
                .collect()
        }
    }

    impl BindHost for MockHost {
        fn list(&mut self) -> Result<Vec<HostBind>, ShortcutError> {
            Ok(self.0.lock().unwrap().binds.clone())
        }

        fn bind(&mut self, chord: &Chord, command: &str) -> Result<(), ShortcutError> {
            let mut state = self.0.lock().unwrap();
            if state.fail_bind_on.as_deref() == Some(chord.key.as_str()) {
                return Err(ShortcutError::Ipc(std::io::Error::other("injected")));
            }
            state.binds.push(HostBind {
                modmask: chord.mods.x11_mask(),
                key: chord.key.clone(),
                dispatcher: "exec".to_owned(),
                arg: command.to_owned(),
            });
            Ok(())
        }

        fn unbind(&mut self, chord: &Chord) -> Result<(), ShortcutError> {
            let mut state = self.0.lock().unwrap();
            state
                .binds
                .retain(|b| !(b.modmask == chord.mods.x11_mask() && b.key == chord.key));
            Ok(())
        }
    }

    fn toggle(chord: &str) -> ShortcutBinding {
        ShortcutBinding::Toggle {
            chord: chord.to_owned(),
        }
    }

    #[test]
    fn parse_format_round_trips() {
        for canonical in [
            "Super + Shift + C",
            "Super + Q",
            "Ctrl + Alt + F4",
            "Super + Ctrl + Alt + Shift + Space",
            "Super + F9",
        ] {
            let chord = Chord::parse(canonical).unwrap();
            assert_eq!(chord.to_string(), canonical);
            assert_eq!(Chord::parse(&chord.to_string()).unwrap(), chord);
        }
    }

    #[test]
    fn parse_normalises_case_and_modifier_order() {
        assert_eq!(
            Chord::parse("shift+super+c").unwrap().to_string(),
            "Super + Shift + C"
        );
        assert_eq!(
            Chord::parse("CONTROL + alt + f4").unwrap().to_string(),
            "Ctrl + Alt + F4"
        );
        assert_eq!(
            Chord::parse("super + space").unwrap().to_string(),
            "Super + Space"
        );
    }

    #[test]
    fn unparseable_chords_are_invalid_not_incomplete() {
        assert!(matches!(
            Chord::parse(""),
            Err(ShortcutError::InvalidChord { .. })
        ));
        assert!(matches!(
            Chord::parse("Super + Shift"),
            Err(ShortcutError::InvalidChord { .. })
        ));
        assert!(matches!(
            Chord::parse("Super + C + D"),
            Err(ShortcutError::InvalidChord { .. })
        ));
    }

    #[test]
    fn x11_masks_match_live_hyprland_values() {
        // ADR-002: verified against j/binds on a live session.
        assert_eq!(
            Chord::parse("Super + Shift + C").unwrap().mods.x11_mask(),
            65
        );
        assert_eq!(
            Chord::parse("Super + Ctrl + C").unwrap().mods.x11_mask(),
            68
        );
        assert_eq!(Chord::parse("Super + Q").unwrap().mods.x11_mask(), 64);
    }

    #[test]
    fn bare_keys_bind_and_classify_as_bare() {
        let host = MockHost::default();
        let mut service = ShortcutService::new(host.clone(), commands());
        service.apply_binding(&toggle("F8")).unwrap();
        assert_eq!(
            host.bound_keys(),
            vec![(0, "F8".to_owned(), "busctl-toggle".to_owned())]
        );
        assert!(Chord::parse("F8").unwrap().is_bare());
        assert!(!Chord::parse("Super + F8").unwrap().is_bare());
    }

    #[test]
    fn bare_keys_still_get_conflict_detection() {
        let host = MockHost::with_existing(vec![HostBind {
            modmask: 0,
            key: "F8".to_owned(),
            dispatcher: "exec".to_owned(),
            arg: "something-else".to_owned(),
        }]);
        let mut service = ShortcutService::new(host, commands());
        let error = service.apply_binding(&toggle("F8")).unwrap_err();
        assert!(matches!(error, ShortcutError::Conflict { .. }));
    }

    #[test]
    fn taken_chord_maps_to_the_red_conflict_row_exactly() {
        let host = MockHost::with_existing(vec![HostBind {
            modmask: 64,
            key: "Q".to_owned(),
            dispatcher: "killactive".to_owned(),
            arg: String::new(),
        }]);
        let mut service = ShortcutService::new(host, commands());
        let error = service.apply_binding(&toggle("Super + Q")).unwrap_err();
        assert!(matches!(error, ShortcutError::Conflict { .. }));
        assert_eq!(
            error.to_string(),
            "`Super + Q` is already bound in Hyprland (`killactive`). Record another combo, or keep the previous one."
        );
    }

    #[test]
    fn conflict_owner_includes_dispatcher_argument() {
        let host = MockHost::with_existing(vec![HostBind {
            modmask: 65,
            key: "C".to_owned(),
            dispatcher: "exec".to_owned(),
            arg: "omarchy-launch-webapp".to_owned(),
        }]);
        let mut service = ShortcutService::new(host, commands());
        let error = service
            .apply_binding(&toggle("Super + Shift + C"))
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "`Super + Shift + C` is already bound in Hyprland (`exec omarchy-launch-webapp`). Record another combo, or keep the previous one."
        );
    }

    #[test]
    fn the_previous_binding_survives_a_failed_apply() {
        let host = MockHost::default();
        let mut service = ShortcutService::new(host.clone(), commands());
        service.apply_binding(&toggle("Super + Shift + C")).unwrap();
        assert_eq!(host.bound_keys().len(), 1);

        host.0.lock().unwrap().binds.push(HostBind {
            modmask: 64,
            key: "Q".to_owned(),
            dispatcher: "killactive".to_owned(),
            arg: String::new(),
        });
        let error = service.apply_binding(&toggle("Super + Q")).unwrap_err();
        assert!(matches!(error, ShortcutError::Conflict { .. }));
        let keys = host.bound_keys();
        assert!(
            keys.contains(&(65, "C".to_owned(), "busctl-toggle".to_owned())),
            "previous binding was dropped: {keys:?}"
        );
    }

    #[test]
    fn a_failed_bind_rolls_back_and_keeps_the_old_binding() {
        let host = MockHost::default();
        let mut service = ShortcutService::new(host.clone(), commands());
        service.apply_binding(&toggle("Super + Shift + C")).unwrap();
        host.0.lock().unwrap().fail_bind_on = Some("F9".to_owned());
        let error = service.apply_binding(&toggle("Super + F9")).unwrap_err();
        assert!(matches!(error, ShortcutError::Ipc(_)));
        assert_eq!(
            host.bound_keys(),
            vec![(65, "C".to_owned(), "busctl-toggle".to_owned())]
        );
    }

    #[test]
    fn rebinding_replaces_the_old_chord() {
        let host = MockHost::default();
        let mut service = ShortcutService::new(host.clone(), commands());
        service.apply_binding(&toggle("Super + Shift + C")).unwrap();
        service.apply_binding(&toggle("Super + F9")).unwrap();
        assert_eq!(
            host.bound_keys(),
            vec![(64, "F9".to_owned(), "busctl-toggle".to_owned())]
        );
    }

    #[test]
    fn a_stale_bind_from_a_dead_peck_is_adopted_not_duplicated() {
        let host = MockHost::with_existing(vec![HostBind {
            modmask: 65,
            key: "F9".to_owned(),
            dispatcher: "exec".to_owned(),
            arg: "busctl-toggle".to_owned(),
        }]);
        let mut service = ShortcutService::new(host.clone(), commands());
        service
            .apply_binding(&toggle("Super + Shift + F9"))
            .unwrap();
        assert_eq!(
            host.bound_keys(),
            vec![(65, "F9".to_owned(), "busctl-toggle".to_owned())],
            "identical existing bind was duplicated"
        );
        service.clear_all().unwrap();
        assert!(host.bound_keys().is_empty(), "adopted bind was not cleared");
    }

    #[test]
    fn own_bind_is_not_a_conflict() {
        let host = MockHost::with_existing(vec![HostBind {
            modmask: 65,
            key: "C".to_owned(),
            dispatcher: "exec".to_owned(),
            arg: "busctl-toggle".to_owned(),
        }]);
        let mut service = ShortcutService::new(host, commands());
        service.apply_binding(&toggle("Super + Shift + C")).unwrap();
    }

    #[test]
    fn separate_start_and_stop_bind_two_chords() {
        let host = MockHost::default();
        let mut service = ShortcutService::new(host.clone(), commands());
        service
            .apply_binding(&ShortcutBinding::Separate {
                start: "Super + F9".to_owned(),
                stop: "Super + F10".to_owned(),
            })
            .unwrap();
        assert_eq!(
            host.bound_keys(),
            vec![
                (64, "F9".to_owned(), "busctl-start".to_owned()),
                (64, "F10".to_owned(), "busctl-stop".to_owned()),
            ]
        );
    }

    #[test]
    fn identical_start_and_stop_chords_are_rejected() {
        let mut service = ShortcutService::new(MockHost::default(), commands());
        let error = service
            .apply_binding(&ShortcutBinding::Separate {
                start: "Super + F9".to_owned(),
                stop: "Super + F9".to_owned(),
            })
            .unwrap_err();
        assert!(matches!(error, ShortcutError::Conflict { .. }));
    }

    #[test]
    fn clear_releases_everything() {
        let host = MockHost::default();
        let mut service = ShortcutService::new(host.clone(), commands());
        service.apply_binding(&toggle("Super + Shift + C")).unwrap();
        service.clear_all().unwrap();
        assert!(host.bound_keys().is_empty());
    }

    #[test]
    fn reapply_restores_missing_binds_without_duplicating() {
        let host = MockHost::default();
        let mut service = ShortcutService::new(host.clone(), commands());
        service.apply_binding(&toggle("Super + Shift + C")).unwrap();
        service.reapply().unwrap();
        assert_eq!(host.bound_keys().len(), 1, "reapply duplicated a bind");
        host.0.lock().unwrap().binds.clear();
        service.reapply().unwrap();
        assert_eq!(
            host.bound_keys(),
            vec![(65, "C".to_owned(), "busctl-toggle".to_owned())]
        );
    }

    /// Touches the live compositor: binds a harmless chord, verifies it is
    /// listed, unbinds it. Run manually with
    /// `cargo test -p peck-backend -- --ignored live_hyprland`.
    #[test]
    #[ignore = "binds and unbinds a chord on the live Hyprland session"]
    fn live_hyprland_bind_roundtrip() {
        let mut host = HyprlandHost;
        let chord = Chord::parse("Super + Shift + F9").unwrap();
        host.bind(&chord, "true").unwrap();
        let listed = host
            .list()
            .unwrap()
            .into_iter()
            .any(|b| b.modmask == 65 && b.key.eq_ignore_ascii_case("F9") && b.arg == "true");
        host.unbind(&chord).unwrap();
        assert!(listed, "bound chord did not appear in j/binds");
        let still = host
            .list()
            .unwrap()
            .into_iter()
            .any(|b| b.modmask == 65 && b.key.eq_ignore_ascii_case("F9"));
        assert!(!still, "unbind left the chord in j/binds");
    }
}
