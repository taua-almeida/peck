//! peck's domain model: timing units, configuration, and the traits
//! `backend` implements.
//!
//! This crate is deliberately inert — no GTK, no I/O, no clocks. Everything
//! here is plain data and conversion, testable without a desktop session.

pub mod config_io;
pub mod model;
pub mod traits;
pub mod units;

pub use config_io::ConfigError;
pub use model::{Behaviour, Config, MouseButton, RunLimit, RunState, ShortcutBinding, TrayConfig};
pub use traits::{Clicker, Shortcuts};
pub use units::{Duration, Interval, Unit};
