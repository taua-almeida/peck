//! Contracts `backend` implements. `core` stays free of I/O and GTK, so
//! these traits carry no runtime of their own.

use std::error::Error;

use crate::{Config, RunState, ShortcutBinding};

/// Drives synthetic clicks. Implemented by `backend`.
///
/// The non-negotiable invariant: any button an implementation
/// presses must be released again on stop, drop, error, panic, signal, and
/// session end. No path may leave a button held.
pub trait Clicker {
    type Error: Error + Send + Sync + 'static;

    /// Starts a run described by `config`. Returns an error if a run is
    /// already active.
    fn start(&mut self, config: &Config) -> Result<(), Self::Error>;

    /// Stops the current run, releasing any pressed button. A no-op when
    /// idle.
    fn stop(&mut self) -> Result<(), Self::Error>;

    /// Whether a run is active right now.
    fn state(&self) -> RunState;
}

/// Registers global shortcuts. Implemented by `backend`.
///
/// How triggered shortcuts are delivered back to the caller is the
/// implementation's contract to define — it depends on the event-loop
/// integration settled on in _docs/adr-002.
pub trait Shortcuts {
    type Error: Error + Send + Sync + 'static;

    /// Applies `binding`, replacing any previous one. On failure the
    /// previously working binding must stay bound.
    fn apply(&mut self, binding: &ShortcutBinding) -> Result<(), Self::Error>;

    /// Releases every binding this service holds.
    fn clear(&mut self) -> Result<(), Self::Error>;
}
