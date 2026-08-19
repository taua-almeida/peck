//! peck's GTK4 UI as a library crate: the window shell, the cards, and
//! the widgets. The `peck` binary in `main.rs` is a thin launcher over
//! this.

pub mod cards;
pub mod menu;
pub mod state;
pub mod theme;
pub mod tray;
pub mod widgets;
pub mod window;
