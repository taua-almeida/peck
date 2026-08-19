//! Adversarial release tests (node N14): actively try to leave a button
//! pressed through the engine's public API, with a hostile mock backend.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use peck_backend::Engine;
use peck_backend::pointer::{Pointer, PointerError};
use peck_core::{Behaviour, Clicker, Config, Interval, MouseButton, RunLimit, RunState};

/// A backend that can be told to fail or stall, while counting calls.
#[derive(Clone, Default)]
struct HostileMock {
    presses: Arc<AtomicUsize>,
    releases: Arc<AtomicUsize>,
    release_attempts: Arc<AtomicUsize>,
    fail_releases: Arc<AtomicUsize>,
    fail_press_at: Arc<AtomicUsize>,
    release_delay: Arc<Mutex<Duration>>,
}

fn injected_error() -> PointerError {
    PointerError::Backend(wayland_client::backend::WaylandError::Io(
        std::io::Error::other("injected"),
    ))
}

impl Pointer for HostileMock {
    fn press(&mut self, _button: MouseButton) -> Result<(), PointerError> {
        let n = self.presses.fetch_add(1, Ordering::SeqCst) + 1;
        if self.fail_press_at.load(Ordering::SeqCst) == n {
            return Err(injected_error());
        }
        Ok(())
    }

    fn release(&mut self, _button: MouseButton) -> Result<(), PointerError> {
        self.release_attempts.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(*self.release_delay.lock().unwrap());
        if self.fail_releases.load(Ordering::SeqCst) > 0 {
            self.fail_releases.fetch_sub(1, Ordering::SeqCst);
            return Err(injected_error());
        }
        self.releases.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

fn hold_config() -> Config {
    Config {
        behaviour: Behaviour::Hold,
        run_limit: RunLimit::UntilStopped,
        ..Config::default()
    }
}

fn repeat_config(ms: u64) -> Config {
    Config {
        behaviour: Behaviour::Repeat,
        interval: Interval::from_millis(ms),
        run_limit: RunLimit::UntilStopped,
        ..Config::default()
    }
}

fn wait_idle(engine: &Engine<HostileMock>) {
    let deadline = Instant::now() + Duration::from_secs(2);
    while engine.state() == RunState::Active && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(engine.state(), RunState::Idle);
}

#[test]
fn a_failing_release_is_retried_on_the_way_out() {
    let mock = HostileMock::default();
    mock.fail_releases.store(1, Ordering::SeqCst);
    let mut engine = Engine::new(mock.clone());
    engine.start(&hold_config()).unwrap();
    std::thread::sleep(Duration::from_millis(20));
    engine.stop().unwrap();
    // First release errored; the guard's drop retried and succeeded.
    assert!(mock.release_attempts.load(Ordering::SeqCst) >= 2);
    assert_eq!(mock.releases.load(Ordering::SeqCst), 1);
}

#[test]
fn a_failing_press_still_gets_a_release_attempt() {
    let mock = HostileMock::default();
    mock.fail_press_at.store(1, Ordering::SeqCst);
    let mut engine = Engine::new(mock.clone());
    engine.start(&hold_config()).unwrap();
    wait_idle(&engine);
    // The press's real effect is unknown, so a release must be attempted.
    assert!(
        mock.release_attempts.load(Ordering::SeqCst) >= 1,
        "no release attempted after a failed press"
    );
}

#[test]
fn drop_waits_for_a_slow_release() {
    let mock = HostileMock::default();
    *mock.release_delay.lock().unwrap() = Duration::from_millis(50);
    let mut engine = Engine::new(mock.clone());
    engine.start(&hold_config()).unwrap();
    std::thread::sleep(Duration::from_millis(20));
    drop(engine);
    assert_eq!(
        mock.releases.load(Ordering::SeqCst),
        1,
        "drop returned before the release finished"
    );
}

#[test]
fn interleaved_runs_reuse_the_engine_cleanly() {
    let mock = HostileMock::default();
    let mut engine = Engine::new(mock.clone());
    for _ in 0..10 {
        engine.start(&repeat_config(5)).unwrap();
        std::thread::sleep(Duration::from_millis(12));
        engine.stop().unwrap();
        engine.start(&hold_config()).unwrap();
        engine.stop().unwrap();
    }
    assert_eq!(
        mock.presses.load(Ordering::SeqCst),
        mock.releases.load(Ordering::SeqCst),
        "presses and releases diverged across interleaved runs"
    );
    assert_eq!(engine.state(), RunState::Idle);
}

#[test]
fn a_run_that_ends_on_its_own_can_be_restarted() {
    let mock = HostileMock::default();
    let mut engine = Engine::new(mock.clone());
    let capped = Config {
        behaviour: Behaviour::Repeat,
        interval: Interval::from_millis(5),
        run_limit: RunLimit::For(peck_core::Duration::from_millis(20)),
        ..Config::default()
    };
    engine.start(&capped).unwrap();
    wait_idle(&engine);
    engine.start(&capped).unwrap();
    wait_idle(&engine);
    assert_eq!(
        mock.presses.load(Ordering::SeqCst),
        mock.releases.load(Ordering::SeqCst)
    );
}
