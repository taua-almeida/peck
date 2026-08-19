//! Pointer emission and global shortcuts for peck.
//!
//! `engine` implements [`peck_core::Clicker`] (node N4); `shortcuts`
//! implements [`peck_core::Shortcuts`] (node N5). The tier-2 spikes under
//! `examples/` are throwaway by design.

pub mod engine;
pub mod guardian;
pub mod pointer;
pub mod shortcuts;

pub use engine::{Engine, EngineError, install_signal_release};
pub use guardian::{GUARDIAN_ARG, GuardedPointer, guardian_main};
pub use pointer::{Pointer, PointerError, WaylandPointer};
pub use shortcuts::{Chord, Commands, HyprlandHost, Mods, ShortcutError, ShortcutService};
