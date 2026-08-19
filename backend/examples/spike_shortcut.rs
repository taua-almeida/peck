//! Tier-2 spike (node N3): determine how peck receives a global toggle chord
//! on Hyprland, and whether shortcut conflicts can be detected truthfully.
//!
//! Throwaway by design — no production abstractions. Findings live in
//! `docs/adr-002-global-shortcuts.md`.
//!
//! Subcommands:
//!   listen                 own org.peck.Spike1 on the session bus; every
//!                          Toggle() call flips a stub state and logs it —
//!                          the target of a Hyprland `bind = ..., exec,
//!                          busctl call ...` line
//!   portal                 exercise the XDG GlobalShortcuts portal via
//!                          ashpd: create a session, bind a shortcut with a
//!                          preferred trigger, list what came back, then
//!                          report every Activated signal for 20 s
//!   conflicts <MODS> <KEY> query Hyprland IPC for existing binds on the
//!                          chord (e.g. `conflicts SUPER+SHIFT C`); prints
//!                          each owner, exits 1 if the chord is taken

use std::env;
use std::error::Error;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
use futures_util::StreamExt;

const USAGE: &str = "usage: spike_shortcut listen | portal | conflicts <MODS> <KEY>";

/// X11-style modifier mask, as Hyprland reports in `binds` and uses
/// internally. `SUPER+SHIFT` == 65.
fn modmask(mods: &str) -> Result<u32, Box<dyn Error>> {
    let mut mask = 0u32;
    for part in mods.split('+').filter(|p| !p.is_empty()) {
        mask |= match part.to_ascii_uppercase().as_str() {
            "SHIFT" => 1,
            "CAPS" | "CAPSLOCK" => 2,
            "CTRL" | "CONTROL" => 4,
            "ALT" | "MOD1" => 8,
            "MOD2" => 16,
            "MOD3" => 32,
            "SUPER" | "WIN" | "LOGO" | "MOD4" => 64,
            "MOD5" => 128,
            other => return Err(format!("unknown modifier {other:?}").into()),
        };
    }
    Ok(mask)
}

/// One request/response exchange over Hyprland's IPC socket.
fn hyprland_ipc(command: &str) -> Result<String, Box<dyn Error>> {
    let runtime = env::var("XDG_RUNTIME_DIR")?;
    let signature = env::var("HYPRLAND_INSTANCE_SIGNATURE")?;
    let path = format!("{runtime}/hypr/{signature}/.socket.sock");
    let mut stream = UnixStream::connect(path)?;
    stream.write_all(command.as_bytes())?;
    let mut reply = String::new();
    stream.read_to_string(&mut reply)?;
    Ok(reply)
}

/// Prints every existing Hyprland bind on `mods`+`key`; Ok(true) = conflict.
fn conflicts(mods: &str, key: &str) -> Result<bool, Box<dyn Error>> {
    let wanted = modmask(mods)?;
    let reply = hyprland_ipc("j/binds")?;
    let binds: serde_json::Value = serde_json::from_str(&reply)?;
    let list = binds.as_array().ok_or("binds reply is not an array")?;
    let mut found = false;
    for bind in list {
        let mask = bind["modmask"].as_u64().unwrap_or(0) as u32;
        let bound_key = bind["key"].as_str().unwrap_or("");
        if mask == wanted && bound_key.eq_ignore_ascii_case(key) {
            found = true;
            println!(
                "CONFLICT: {mods} + {key} -> {} {}",
                bind["dispatcher"].as_str().unwrap_or("?"),
                bind["arg"].as_str().unwrap_or(""),
            );
        }
    }
    if !found {
        println!("free: {mods} + {key} has no existing Hyprland bind");
    }
    Ok(found)
}

/// D-Bus stub: peck's stand-in. `Toggle` flips run state and logs it.
struct SpikeState {
    active: bool,
}

#[zbus::interface(name = "org.peck.Spike1")]
impl SpikeState {
    fn toggle(&mut self) -> bool {
        self.active = !self.active;
        println!("TOGGLE -> {}", if self.active { "active" } else { "idle" });
        self.active
    }
}

async fn listen() -> Result<(), Box<dyn Error>> {
    let _connection = zbus::connection::Builder::session()?
        .name("org.peck.Spike1")?
        .serve_at("/org/peck/Spike1", SpikeState { active: false })?
        .build()
        .await?;
    println!("listening on org.peck.Spike1 (session bus); Toggle() flips the stub");
    std::future::pending::<()>().await;
    Ok(())
}

async fn portal() -> Result<(), Box<dyn Error>> {
    let step = Duration::from_secs(10);
    println!("portal: registering host app id org.peck.spike");
    let app_id: ashpd::AppID = "org.peck.spike".parse()?;
    tokio::time::timeout(step, ashpd::register_host_app(app_id)).await??;
    println!("portal: connecting to org.freedesktop.portal.GlobalShortcuts");
    let shortcuts = tokio::time::timeout(step, GlobalShortcuts::new()).await??;
    println!("portal: proxy ok, creating session");
    let session =
        tokio::time::timeout(step, shortcuts.create_session(Default::default())).await??;
    println!("portal: session ok, binding `toggle` (preferred SUPER+SHIFT+C)");
    let new_shortcut =
        NewShortcut::new("toggle", "Toggle peck clicking").preferred_trigger("SUPER+SHIFT+C");
    let request = tokio::time::timeout(
        step,
        shortcuts.bind_shortcuts(&session, &[new_shortcut], None, Default::default()),
    )
    .await??;
    let bound = request.response()?;
    for s in bound.shortcuts() {
        println!(
            "portal: bound id={:?} description={:?} trigger={:?}",
            s.id(),
            s.description(),
            s.trigger_description()
        );
    }
    println!("portal: listening for Activated for 20 s — fire it via");
    println!("portal:   hyprctl dispatch global <appid>:toggle");
    let mut activated = shortcuts.receive_activated().await?;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        match tokio::time::timeout_at(deadline, activated.next()).await {
            Ok(Some(event)) => println!("portal: ACTIVATED id={:?}", event.shortcut_id()),
            Ok(None) => {
                println!("portal: activation stream ended");
                break;
            }
            Err(_) => {
                println!("portal: 20 s window over");
                break;
            }
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("listen") => tokio::runtime::Runtime::new()?.block_on(listen()),
        Some("portal") => tokio::runtime::Runtime::new()?.block_on(portal()),
        Some("conflicts") => {
            let mods = args.get(1).ok_or(USAGE)?;
            let key = args.get(2).ok_or(USAGE)?;
            if conflicts(mods, key)? {
                std::process::exit(1);
            }
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}
