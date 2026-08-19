//! Tier-2 spike (node N2): prove a synthetic mouse press/release reaches a
//! real application under Hyprland, and measure achievable timer accuracy.
//!
//! Throwaway by design — no production abstractions. Findings live in
//! `docs/adr-001-pointer-emission.md`.
//!
//! Subcommands:
//!   probe                        list Wayland globals, report protocol support
//!   warp <x> <y> <ext_w> <ext_h> absolute motion in layout coordinates
//!   click <left|right>           press + release at the current position
//!   press <left|right>           press only, then disconnect (tests what the
//!                                compositor does with a held button when the
//!                                emitting client dies)
//!   release <left|right>         release only (recovery for `press`)
//!   hold <ms>                    press left, wait, release — hold semantics
//!   storm <ms> <count> [spin]    repeated clicks on a monotonic deadline
//!                                schedule; prints per-tick lateness stats

use std::env;
use std::error::Error;
use std::time::{Duration, Instant};

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_pointer::ButtonState;
use wayland_client::protocol::wl_registry;
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle};
use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1;
use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1;

/// Linux evdev button codes, the currency of wl_pointer.button.
const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;

const USAGE: &str = "usage: spike_pointer \
probe | warp <x> <y> <ext_w> <ext_h> | click <left|right> | \
press <left|right> | release <left|right> | hold <ms> | storm <ms> <count> [spin]";

struct App;

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for App {
    fn event(
        _state: &mut Self,
        _proxy: &wl_registry::WlRegistry,
        _event: wl_registry::Event,
        _data: &GlobalListContents,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

wayland_client::delegate_noop!(App: ignore ZwlrVirtualPointerManagerV1);
wayland_client::delegate_noop!(App: ignore ZwlrVirtualPointerV1);

/// One connected virtual pointer.
struct Session {
    conn: Connection,
    queue: EventQueue<App>,
    app: App,
    pointer: ZwlrVirtualPointerV1,
    started: Instant,
}

impl Session {
    fn connect() -> Result<Self, Box<dyn Error>> {
        let conn = Connection::connect_to_env()?;
        let (globals, queue) = registry_queue_init::<App>(&conn)?;
        let qh = queue.handle();
        let manager: ZwlrVirtualPointerManagerV1 = globals.bind(&qh, 1..=2, ())?;
        let pointer = manager.create_virtual_pointer(None, &qh, ());
        let mut session = Self {
            conn,
            queue,
            app: App,
            pointer,
            started: Instant::now(),
        };
        session.sync()?;
        Ok(session)
    }

    fn timestamp_ms(&self) -> u32 {
        u32::try_from(self.started.elapsed().as_millis()).unwrap_or(u32::MAX)
    }

    fn flush(&self) -> Result<(), Box<dyn Error>> {
        self.conn.flush()?;
        Ok(())
    }

    /// Blocks until the compositor has processed everything sent so far.
    fn sync(&mut self) -> Result<(), Box<dyn Error>> {
        self.queue.roundtrip(&mut self.app)?;
        Ok(())
    }

    fn button(&self, code: u32, state: ButtonState) -> Result<(), Box<dyn Error>> {
        self.pointer.button(self.timestamp_ms(), code, state);
        self.pointer.frame();
        self.flush()
    }

    fn click(&self, code: u32) -> Result<(), Box<dyn Error>> {
        self.button(code, ButtonState::Pressed)?;
        self.button(code, ButtonState::Released)
    }

    fn warp(&self, x: u32, y: u32, ext_w: u32, ext_h: u32) -> Result<(), Box<dyn Error>> {
        self.pointer
            .motion_absolute(self.timestamp_ms(), x, y, ext_w, ext_h);
        self.pointer.frame();
        self.flush()
    }
}

fn probe() -> Result<(), Box<dyn Error>> {
    let conn = Connection::connect_to_env()?;
    let (globals, _queue) = registry_queue_init::<App>(&conn)?;
    let mut found = false;
    for global in globals.contents().clone_list() {
        if global.interface.contains("pointer") || global.interface.contains("input") {
            println!("{} v{}", global.interface, global.version);
        }
        if global.interface == "zwlr_virtual_pointer_manager_v1" {
            found = true;
        }
    }
    if found {
        println!("OK: zwlr_virtual_pointer_manager_v1 is advertised");
    } else {
        println!("MISSING: zwlr_virtual_pointer_manager_v1 not advertised");
    }
    Ok(())
}

fn parse_button(name: &str) -> Result<u32, Box<dyn Error>> {
    match name {
        "left" => Ok(BTN_LEFT),
        "right" => Ok(BTN_RIGHT),
        other => Err(format!("unknown button {other:?}; {USAGE}").into()),
    }
}

/// Sleeps until `deadline`; with `spin`, finishes the last stretch on a busy
/// wait for tighter accuracy at 1 ms intervals.
fn wait_until(deadline: Instant, spin: bool) {
    if spin {
        let margin = Duration::from_micros(300);
        if let Some(coarse) = deadline.checked_sub(margin) {
            let now = Instant::now();
            if coarse > now {
                std::thread::sleep(coarse - now);
            }
        }
        while Instant::now() < deadline {
            std::hint::spin_loop();
        }
    } else {
        let now = Instant::now();
        if deadline > now {
            std::thread::sleep(deadline - now);
        }
    }
}

fn storm(interval_ms: u64, count: u32, spin: bool) -> Result<(), Box<dyn Error>> {
    let mut session = Session::connect()?;
    let interval = Duration::from_millis(interval_ms);
    let start = Instant::now();
    let mut worst = Duration::ZERO;
    let mut total_late = Duration::ZERO;
    for tick in 0..count {
        let deadline = start + interval * tick;
        wait_until(deadline, spin);
        let late = deadline.elapsed();
        worst = worst.max(late);
        total_late += late;
        session.click(BTN_LEFT)?;
    }
    session.sync()?;
    let elapsed = start.elapsed();
    let expected = interval * count.max(1).saturating_sub(1).max(1);
    println!(
        "storm: {count} clicks at {interval_ms} ms ({}), wall {:.3} s, ideal {:.3} s",
        if spin { "sleep+spin" } else { "sleep" },
        elapsed.as_secs_f64(),
        expected.as_secs_f64(),
    );
    println!(
        "tick lateness: mean {} us, worst {} us",
        total_late.as_micros() / u128::from(count.max(1)),
        worst.as_micros(),
    );
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let arg = |i: usize| -> Result<&str, Box<dyn Error>> {
        args.get(i).map(String::as_str).ok_or_else(|| USAGE.into())
    };
    match args.first().map(String::as_str) {
        Some("probe") => probe(),
        Some("warp") => {
            let (x, y) = (arg(1)?.parse()?, arg(2)?.parse()?);
            let (w, h) = (arg(3)?.parse()?, arg(4)?.parse()?);
            let mut session = Session::connect()?;
            session.warp(x, y, w, h)?;
            session.sync()
        }
        Some("click") => {
            let code = parse_button(arg(1)?)?;
            let mut session = Session::connect()?;
            session.click(code)?;
            session.sync()
        }
        Some("press") => {
            let code = parse_button(arg(1)?)?;
            let mut session = Session::connect()?;
            session.button(code, ButtonState::Pressed)?;
            session.sync()?;
            println!("pressed; exiting without release to observe compositor cleanup");
            Ok(())
        }
        Some("release") => {
            let code = parse_button(arg(1)?)?;
            let mut session = Session::connect()?;
            session.button(code, ButtonState::Released)?;
            session.sync()
        }
        Some("hold") => {
            let ms: u64 = arg(1)?.parse()?;
            let mut session = Session::connect()?;
            session.button(BTN_LEFT, ButtonState::Pressed)?;
            session.sync()?;
            std::thread::sleep(Duration::from_millis(ms));
            session.button(BTN_LEFT, ButtonState::Released)?;
            session.sync()?;
            println!("held left for {ms} ms");
            Ok(())
        }
        Some("storm") => {
            let ms: u64 = arg(1)?.parse()?;
            let count: u32 = arg(2)?.parse()?;
            let spin = args.get(3).map(String::as_str) == Some("spin");
            storm(ms, count, spin)
        }
        _ => Err(USAGE.into()),
    }
}
