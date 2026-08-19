//! StatusNotifierItem for Waybar's tray module (node N9), via ksni.
//!
//! The tray is a pure view plus an event source: clicks are forwarded to
//! the GTK side through the `on_event` callback (invoked on the ksni
//! service thread — marshal to the main loop before touching widgets),
//! and state flows back in through [`Tray::set_state`]. Icons are embedded
//! ARGB pixmaps decoded from the N7 assets, so the tray works before the
//! hicolor theme is installed system-wide.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gtk::prelude::*;
use gtk4 as gtk;
use ksni::blocking::TrayMethods;
use peck_core::{Interval, RunState};

/// What the user did on the tray item. The right-click menu mirrors the
/// window's overflow menu (finalised by node N12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    /// Left click: start/stop clicking.
    Toggle,
    /// Menu: bring the window back.
    ShowWindow,
    /// Menu: About.
    About,
    /// Menu: quit for real.
    Quit,
}

type EventSink = Arc<dyn Fn(TrayEvent) + Send + Sync>;

struct PeckTray {
    state: RunState,
    tooltip: String,
    idle_icons: Vec<ksni::Icon>,
    active_icons: Vec<ksni::Icon>,
    on_event: EventSink,
}

impl ksni::Tray for PeckTray {
    fn id(&self) -> String {
        "peck".into()
    }

    fn title(&self) -> String {
        "peck".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        match self.state {
            RunState::Idle => self.idle_icons.clone(),
            RunState::Active => self.active_icons.clone(),
        }
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: self.tooltip.clone(),
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        (self.on_event)(TrayEvent::Toggle);
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::{MenuItem, StandardItem};
        vec![
            MenuItem::Standard(StandardItem {
                label: "Show peck".into(),
                activate: Box::new(|tray: &mut Self| (tray.on_event)(TrayEvent::ShowWindow)),
                ..Default::default()
            }),
            MenuItem::Separator,
            MenuItem::Standard(StandardItem {
                label: "About".into(),
                activate: Box::new(|tray: &mut Self| (tray.on_event)(TrayEvent::About)),
                ..Default::default()
            }),
            MenuItem::Standard(StandardItem {
                label: "Quit".into(),
                activate: Box::new(|tray: &mut Self| (tray.on_event)(TrayEvent::Quit)),
                ..Default::default()
            }),
        ]
    }
}

/// The running tray service.
pub struct Tray {
    handle: ksni::blocking::Handle<PeckTray>,
}

impl Tray {
    /// Spawns the StatusNotifierItem. `on_event` is called on the ksni
    /// service thread.
    pub fn spawn(
        on_event: impl Fn(TrayEvent) + Send + Sync + 'static,
    ) -> Result<Self, ksni::Error> {
        let tray = PeckTray {
            state: RunState::Idle,
            tooltip: tooltip_for(RunState::Idle, None),
            idle_icons: decode_icons(&[
                include_bytes!("../../assets/icons/hicolor/16x16/apps/peck.png"),
                include_bytes!("../../assets/icons/hicolor/24x24/apps/peck.png"),
                include_bytes!("../../assets/icons/hicolor/32x32/apps/peck.png"),
                include_bytes!("../../assets/icons/hicolor/64x64/apps/peck.png"),
            ]),
            active_icons: decode_icons(&[
                include_bytes!("../../assets/icons/hicolor/16x16/apps/peck-active.png"),
                include_bytes!("../../assets/icons/hicolor/24x24/apps/peck-active.png"),
                include_bytes!("../../assets/icons/hicolor/32x32/apps/peck-active.png"),
                include_bytes!("../../assets/icons/hicolor/64x64/apps/peck-active.png"),
            ]),
            on_event: Arc::new(on_event),
        };
        let handle = tray.spawn()?;
        Ok(Self { handle })
    }

    /// Reflects a run-state change: icon swap plus tooltip. `interval` is
    /// shown in the Active tooltip (`peck — Active · 100 ms`).
    pub fn set_state(&self, state: RunState, interval: Option<Interval>) {
        self.handle.update(|tray| {
            tray.state = state;
            tray.tooltip = tooltip_for(state, interval);
        });
    }

    /// Removes the item from the tray and stops the service.
    pub fn shutdown(self) {
        self.handle.shutdown().wait();
    }
}

/// DESIGN.md tooltip copy: `peck — Active · 100 ms`.
fn tooltip_for(state: RunState, interval: Option<Interval>) -> String {
    match (state, interval) {
        (RunState::Idle, _) => "peck — Idle".to_owned(),
        (RunState::Active, Some(interval)) => {
            format!("peck — Active · {}", interval_label(interval))
        }
        (RunState::Active, None) => "peck — Active".to_owned(),
    }
}

/// A short human interval: `100 ms` below a second, `2.5 s` above.
fn interval_label(interval: Interval) -> String {
    let ms = interval.as_millis();
    if ms < 1000 {
        format!("{ms} ms")
    } else {
        let secs = interval.as_secs_f64();
        if (secs - secs.round()).abs() < 1e-9 {
            format!("{} s", secs.round() as u64)
        } else {
            format!("{secs:.1} s")
        }
    }
}

/// Decodes embedded PNGs into the ARGB32 (network order) pixmaps SNI wants.
fn decode_icons(pngs: &[&'static [u8]]) -> Vec<ksni::Icon> {
    pngs.iter().filter_map(|bytes| decode_icon(bytes)).collect()
}

fn decode_icon(bytes: &'static [u8]) -> Option<ksni::Icon> {
    let texture = gtk::gdk::Texture::from_bytes(&gtk::glib::Bytes::from_static(bytes)).ok()?;
    let width = texture.width();
    let height = texture.height();
    let stride = usize::try_from(width).ok()? * 4;
    let mut data = vec![0u8; stride * usize::try_from(height).ok()?];
    texture.download(&mut data, stride);
    // GDK downloads little-endian ARGB32, i.e. B,G,R,A bytes; SNI wants
    // A,R,G,B in network order.
    for pixel in data.chunks_exact_mut(4) {
        let (b, g, r, a) = (pixel[0], pixel[1], pixel[2], pixel[3]);
        pixel[0] = a;
        pixel[1] = r;
        pixel[2] = g;
        pixel[3] = b;
    }
    Some(ksni::Icon {
        width,
        height,
        data,
    })
}

/// Close-to-tray: when `enabled`, closing the window hides it instead of
/// quitting. Node N12 binds `enabled` to the Tray card switch.
pub fn wire_close_to_tray(window: &gtk::ApplicationWindow, enabled: Rc<Cell<bool>>) {
    window.connect_close_request(move |window| {
        if enabled.get() {
            window.set_visible(false);
            gtk::glib::Propagation::Stop
        } else {
            gtk::glib::Propagation::Proceed
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltip_matches_the_design_copy() {
        assert_eq!(
            tooltip_for(RunState::Active, Some(Interval::from_millis(100))),
            "peck — Active · 100 ms"
        );
        assert_eq!(tooltip_for(RunState::Idle, None), "peck — Idle");
        assert_eq!(
            tooltip_for(RunState::Active, Some(Interval::from_millis(2500))),
            "peck — Active · 2.5 s"
        );
        assert_eq!(
            tooltip_for(RunState::Active, Some(Interval::from_millis(2000))),
            "peck — Active · 2 s"
        );
    }
}
