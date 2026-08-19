//! The out-of-process release guardian (designed in _docs/adr-001).
//!
//! Hyprland does not release a button when the client that pressed it
//! dies (verified live in the pointer-emission spike), so in-process
//! guarantees cannot survive
//! SIGKILL. [`GuardedPointer`] wraps the real emitter and mirrors every
//! press/release into a small child process over a pipe. If the pipe hits
//! EOF while a button is still marked pressed — the app died uncleanly —
//! the guardian opens its own virtual pointer and emits the release
//! (cross-client release is verified in ADR-001).

use std::collections::HashSet;
use std::io::{BufRead, Write};
use std::process::{Child, ChildStdin, Command, Stdio};

use peck_core::MouseButton;

use crate::pointer::{Pointer, PointerError, WaylandPointer};

/// The argument the peck binary recognises to run as the guardian child.
pub const GUARDIAN_ARG: &str = "--peck-guardian";

fn button_token(button: MouseButton) -> &'static str {
    match button {
        MouseButton::Left => "left",
        MouseButton::Right => "right",
    }
}

fn parse_button(token: &str) -> Option<MouseButton> {
    match token {
        "left" => Some(MouseButton::Left),
        "right" => Some(MouseButton::Right),
        _ => None,
    }
}

/// Parses one feed line into a (pressed, button) transition.
fn parse_line(line: &str) -> Option<(bool, MouseButton)> {
    let mut parts = line.split_whitespace();
    let op = parts.next()?;
    let button = parse_button(parts.next()?)?;
    match op {
        "P" => Some((true, button)),
        "R" => Some((false, button)),
        _ => None,
    }
}

/// Wraps an emitter and feeds the guardian. Presses are announced before
/// they are emitted and releases confirmed after, so the guardian always
/// errs toward releasing.
pub struct GuardedPointer<P: Pointer> {
    inner: P,
    feed: Option<ChildStdin>,
    child: Option<Child>,
}

impl<P: Pointer> GuardedPointer<P> {
    /// Spawns the guardian child (the current executable with
    /// [`GUARDIAN_ARG`]). On spawn failure the wrapper still works, just
    /// without SIGKILL protection.
    pub fn wrap(inner: P) -> Self {
        let spawned = std::env::current_exe().ok().and_then(|exe| {
            Command::new(exe)
                .arg(GUARDIAN_ARG)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok()
        });
        match spawned {
            Some(mut child) => {
                let feed = child.stdin.take();
                if feed.is_none() {
                    eprintln!("peck: guardian has no stdin; running without SIGKILL protection");
                }
                Self {
                    inner,
                    feed,
                    child: Some(child),
                }
            }
            None => {
                eprintln!("peck: could not spawn guardian; running without SIGKILL protection");
                Self {
                    inner,
                    feed: None,
                    child: None,
                }
            }
        }
    }

    fn notify(&mut self, op: &str, button: MouseButton) {
        if let Some(feed) = self.feed.as_mut()
            && writeln!(feed, "{op} {}", button_token(button))
                .and_then(|()| feed.flush())
                .is_err()
        {
            // The guardian died; keep clicking, protection is just gone.
            self.feed = None;
        }
    }
}

impl<P: Pointer> Pointer for GuardedPointer<P> {
    fn press(&mut self, button: MouseButton) -> Result<(), PointerError> {
        self.notify("P", button);
        self.inner.press(button)
    }

    fn release(&mut self, button: MouseButton) -> Result<(), PointerError> {
        let result = self.inner.release(button);
        if result.is_ok() {
            self.notify("R", button);
        }
        result
    }
}

impl<P: Pointer> Drop for GuardedPointer<P> {
    fn drop(&mut self) {
        // Closing the feed is the shutdown signal; with nothing held the
        // guardian exits immediately, so reaping it is quick.
        self.feed = None;
        if let Some(mut child) = self.child.take() {
            let _ = child.wait();
        }
    }
}

/// The guardian child's entire life: track the feed, and on EOF release
/// whatever the dead parent left pressed. Never returns.
pub fn guardian_main() -> ! {
    let held = track_feed(std::io::stdin().lock());
    if !held.is_empty()
        && let Ok(mut pointer) = WaylandPointer::connect()
    {
        for button in held {
            let _ = pointer.release(button);
        }
    }
    std::process::exit(0)
}

/// Consumes feed lines until EOF; returns the buttons still pressed.
fn track_feed(reader: impl BufRead) -> HashSet<MouseButton> {
    let mut held = HashSet::new();
    for line in reader.lines() {
        let Ok(line) = line else { break };
        match parse_line(&line) {
            Some((true, button)) => {
                held.insert(button);
            }
            Some((false, button)) => {
                held.remove(&button);
            }
            None => {}
        }
    }
    held
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feed_tracking_reflects_the_last_state() {
        let feed = "P left\nR left\nP left\nP right\nR right\n";
        let held = track_feed(feed.as_bytes());
        assert_eq!(held.len(), 1);
        assert!(held.contains(&MouseButton::Left));
    }

    #[test]
    fn balanced_feed_leaves_nothing_held() {
        let feed = "P left\nR left\nP right\nR right\n";
        assert!(track_feed(feed.as_bytes()).is_empty());
    }

    #[test]
    fn garbage_lines_are_ignored() {
        let feed = "hello\nP middle\nP left\nnoise noise\nR left\n";
        assert!(track_feed(feed.as_bytes()).is_empty());
    }

    #[test]
    fn truncated_feed_errs_toward_held() {
        // A press announced but the process died before emitting more.
        let held = track_feed("P left".as_bytes());
        assert!(held.contains(&MouseButton::Left));
    }
}
