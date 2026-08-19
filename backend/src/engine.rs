//! The scheduler behind [`peck_core::Clicker`].
//!
//! Repeat presses and releases on a monotonic deadline schedule (no drift
//! accumulation); Hold presses once and releases on stop or when the run
//! limit expires. The non-negotiable invariant lives here: every path out
//! of a run — stop, drop, error, panic, SIGINT/SIGTERM — releases a
//! pressed button. ADR-001: the compositor never cleans up for us.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use peck_core::{Behaviour, Clicker, Config, MouseButton, RunLimit, RunState};

use crate::pointer::{Pointer, PointerError};

/// Errors from the click engine.
#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("a run is already active")]
    AlreadyActive,
    #[error(transparent)]
    Pointer(#[from] PointerError),
    #[error("failed to install signal handlers: {0}")]
    Signal(#[from] std::io::Error),
}

const IDLE: u8 = 0;
const ACTIVE: u8 = 1;

/// How long the signal path waits for workers to confirm release before the
/// process is allowed to die.
const SIGNAL_RELEASE_GRACE: Duration = Duration::from_millis(500);

type Observer = Arc<dyn Fn(RunState) + Send + Sync>;

/// State shared between an engine handle, its worker thread, and the
/// process-wide signal path.
struct Shared {
    state: AtomicU8,
    stop: Mutex<bool>,
    stopped: Condvar,
}

/// Every live engine, so the signal path can stop them all.
static ENGINES: Mutex<Vec<Weak<Shared>>> = Mutex::new(Vec::new());

/// A poisoned mutex here only means a worker panicked mid-run; the data
/// (a stop flag, a pointer backend) stays usable and the release guarantee
/// must keep working, so poisoning is deliberately ignored.
fn lock_ignore_poison<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    fn new() -> Self {
        Self {
            state: AtomicU8::new(IDLE),
            stop: Mutex::new(false),
            stopped: Condvar::new(),
        }
    }

    fn request_stop(&self) {
        *lock_ignore_poison(&self.stop) = true;
        self.stopped.notify_all();
    }

    fn state(&self) -> RunState {
        if self.state.load(Ordering::SeqCst) == ACTIVE {
            RunState::Active
        } else {
            RunState::Idle
        }
    }

    /// Waits until `deadline` or a stop request. Returns true on stop.
    fn wait_until_or_stop(&self, deadline: Instant) -> bool {
        let mut stop = lock_ignore_poison(&self.stop);
        loop {
            if *stop {
                return true;
            }
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            stop = self
                .stopped
                .wait_timeout(stop, deadline - now)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    fn wait_for_stop(&self) {
        let mut stop = lock_ignore_poison(&self.stop);
        while !*stop {
            stop = self
                .stopped
                .wait(stop)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// Releases the button on drop if it is still held — the panic- and
/// error-path half of the release guarantee.
struct PressGuard<'a, P: Pointer> {
    pointer: &'a mut P,
    button: MouseButton,
    held: bool,
}

impl<'a, P: Pointer> PressGuard<'a, P> {
    fn new(pointer: &'a mut P, button: MouseButton) -> Self {
        Self {
            pointer,
            button,
            held: false,
        }
    }

    fn press(&mut self) -> Result<(), PointerError> {
        // Marked held before emitting: if press() fails half-way the state
        // is unknown, and releasing an unpressed button is harmless while
        // not releasing a pressed one is the worst failure mode.
        self.held = true;
        self.pointer.press(self.button)
    }

    fn release(&mut self) -> Result<(), PointerError> {
        self.pointer.release(self.button)?;
        self.held = false;
        Ok(())
    }
}

impl<P: Pointer> Drop for PressGuard<'_, P> {
    fn drop(&mut self) {
        if self.held {
            let _ = self.pointer.release(self.button);
        }
    }
}

/// Flips the run back to Idle and notifies the observer on every exit from
/// the worker, including panics.
struct RunGuard {
    shared: Arc<Shared>,
    observer: Option<Observer>,
}

impl Drop for RunGuard {
    fn drop(&mut self) {
        self.shared.state.store(IDLE, Ordering::SeqCst);
        if let Some(observer) = &self.observer {
            observer(RunState::Idle);
        }
    }
}

/// The click engine. One engine owns one emission backend; a run happens on
/// a worker thread so `stop` can always interrupt a sleep immediately.
pub struct Engine<P: Pointer + 'static> {
    pointer: Arc<Mutex<P>>,
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
    observer: Option<Observer>,
}

impl<P: Pointer + 'static> Engine<P> {
    pub fn new(pointer: P) -> Self {
        let shared = Arc::new(Shared::new());
        lock_ignore_poison(&ENGINES).push(Arc::downgrade(&shared));
        Self {
            pointer: Arc::new(Mutex::new(pointer)),
            shared,
            worker: None,
            observer: None,
        }
    }

    /// Registers a state observer. Called with `Active` from the thread
    /// calling `start`, and with `Idle` from the worker thread when the run
    /// ends for any reason; UI code must marshal to its main loop itself.
    pub fn set_observer(&mut self, observer: impl Fn(RunState) + Send + Sync + 'static) {
        self.observer = Some(Arc::new(observer));
    }

    fn start_run(&mut self, config: &Config) -> Result<(), EngineError> {
        if self.shared.state() == RunState::Active {
            return Err(EngineError::AlreadyActive);
        }
        // A previous run may have ended on its own; reap its thread first.
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
        *lock_ignore_poison(&self.shared.stop) = false;
        self.shared.state.store(ACTIVE, Ordering::SeqCst);
        if let Some(observer) = &self.observer {
            observer(RunState::Active);
        }
        let shared = Arc::clone(&self.shared);
        let pointer = Arc::clone(&self.pointer);
        let observer = self.observer.clone();
        let config = config.clone();
        self.worker = Some(std::thread::spawn(move || {
            let _run_guard = RunGuard {
                shared: Arc::clone(&shared),
                observer,
            };
            let mut backend = lock_ignore_poison(&pointer);
            let _ = run(&shared, &mut *backend, &config);
        }));
        Ok(())
    }

    fn stop_run(&mut self) -> Result<(), EngineError> {
        self.shared.request_stop();
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
        Ok(())
    }
}

impl<P: Pointer + 'static> Clicker for Engine<P> {
    type Error = EngineError;

    fn start(&mut self, config: &Config) -> Result<(), Self::Error> {
        self.start_run(config)
    }

    fn stop(&mut self) -> Result<(), Self::Error> {
        self.stop_run()
    }

    fn state(&self) -> RunState {
        self.shared.state()
    }
}

impl<P: Pointer + 'static> Drop for Engine<P> {
    fn drop(&mut self) {
        let _ = self.stop_run();
    }
}

/// The run body, on the worker thread. Any error ends the run; `PressGuard`
/// covers the release on the way out.
fn run<P: Pointer>(shared: &Shared, pointer: &mut P, config: &Config) -> Result<(), PointerError> {
    let start = Instant::now();
    let cap = match config.run_limit {
        RunLimit::UntilStopped => None,
        RunLimit::For(duration) => start.checked_add(duration.as_std()),
    };
    let mut guard = PressGuard::new(pointer, config.button);
    match config.behaviour {
        Behaviour::Repeat => {
            let interval = config.interval.as_std();
            let mut deadline = start;
            loop {
                if let Some(cap) = cap
                    && deadline > cap
                {
                    break;
                }
                if shared.wait_until_or_stop(deadline) {
                    break;
                }
                guard.press()?;
                guard.release()?;
                deadline = match deadline.checked_add(interval) {
                    Some(next) => next,
                    None => break,
                };
            }
        }
        Behaviour::Hold => {
            guard.press()?;
            match cap {
                Some(cap) => {
                    shared.wait_until_or_stop(cap);
                }
                None => shared.wait_for_stop(),
            }
            guard.release()?;
        }
    }
    Ok(())
}

/// Asks every live engine to stop, then waits (bounded) until none reports
/// an active run — meaning every pressed button has been released.
fn release_all() {
    let engines: Vec<Arc<Shared>> = {
        let mut registry = lock_ignore_poison(&ENGINES);
        registry.retain(|weak| weak.strong_count() > 0);
        registry.iter().filter_map(Weak::upgrade).collect()
    };
    for shared in &engines {
        shared.request_stop();
    }
    let deadline = Instant::now() + SIGNAL_RELEASE_GRACE;
    for shared in &engines {
        while shared.state() == RunState::Active && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// Installs SIGINT/SIGTERM handlers that release every pressed button
/// before the process dies. Idempotent; call once from main.
pub fn install_signal_release() -> Result<(), EngineError> {
    install_signal_hook(true)
}

fn install_signal_hook(exit_after_release: bool) -> Result<(), EngineError> {
    static INSTALLED: AtomicBool = AtomicBool::new(false);
    if INSTALLED.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let mut signals = signal_hook::iterator::Signals::new([
        signal_hook::consts::SIGINT,
        signal_hook::consts::SIGTERM,
    ])?;
    std::thread::spawn(move || {
        for signal in signals.forever() {
            release_all();
            if exit_after_release {
                let _ = signal_hook::low_level::emulate_default_handler(signal);
            }
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use peck_core::{Duration as RunDuration, Interval};

    /// Engine tests share process-global state (the registry, signals), so
    /// they run serialized.
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum MockEvent {
        Press,
        Release,
    }

    #[derive(Clone, Default)]
    struct MockPointer {
        log: Arc<Mutex<Vec<(MockEvent, Instant)>>>,
        panic_on_press: Option<usize>,
    }

    impl MockPointer {
        fn events(&self) -> Vec<(MockEvent, Instant)> {
            lock_ignore_poison(&self.log).clone()
        }

        fn press_times(&self) -> Vec<Instant> {
            self.events()
                .iter()
                .filter(|(e, _)| *e == MockEvent::Press)
                .map(|(_, t)| *t)
                .collect()
        }

        /// True when every press has a matching release.
        fn balanced(&self) -> bool {
            let events = self.events();
            let presses = events
                .iter()
                .filter(|(e, _)| *e == MockEvent::Press)
                .count();
            let releases = events
                .iter()
                .filter(|(e, _)| *e == MockEvent::Release)
                .count();
            presses == releases
        }
    }

    impl Pointer for MockPointer {
        fn press(&mut self, _button: MouseButton) -> Result<(), PointerError> {
            let mut log = lock_ignore_poison(&self.log);
            log.push((MockEvent::Press, Instant::now()));
            let presses = log.iter().filter(|(e, _)| *e == MockEvent::Press).count();
            drop(log);
            if self.panic_on_press == Some(presses) {
                panic!("injected press failure");
            }
            Ok(())
        }

        fn release(&mut self, _button: MouseButton) -> Result<(), PointerError> {
            lock_ignore_poison(&self.log).push((MockEvent::Release, Instant::now()));
            Ok(())
        }
    }

    fn config(behaviour: Behaviour, interval_ms: u64, limit: RunLimit) -> Config {
        Config {
            behaviour,
            interval: Interval::from_millis(interval_ms),
            run_limit: limit,
            ..Config::default()
        }
    }

    fn wait_for_idle(engine: &Engine<MockPointer>) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while engine.state() == RunState::Active && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(engine.state(), RunState::Idle, "engine never went idle");
    }

    #[test]
    fn repeat_interval_drift_stays_under_5_percent_at_10ms() {
        let _serial = lock_ignore_poison(&TEST_LOCK);
        let mock = MockPointer::default();
        let mut engine = Engine::new(mock.clone());
        let cfg = config(
            Behaviour::Repeat,
            10,
            RunLimit::For(RunDuration::from_millis(395)),
        );
        engine.start_run(&cfg).unwrap();
        wait_for_idle(&engine);
        let presses = mock.press_times();
        assert!(presses.len() >= 30, "only {} presses", presses.len());
        let span = presses[presses.len() - 1] - presses[0];
        let ideal = Duration::from_millis(10) * (presses.len() as u32 - 1);
        let drift = span.abs_diff(ideal).as_secs_f64() / ideal.as_secs_f64();
        assert!(
            drift < 0.05,
            "drift {:.3}% over {} clicks",
            drift * 100.0,
            presses.len()
        );
        assert!(mock.balanced());
    }

    #[test]
    fn stop_releases_a_held_button() {
        let _serial = lock_ignore_poison(&TEST_LOCK);
        let mock = MockPointer::default();
        let mut engine = Engine::new(mock.clone());
        engine
            .start_run(&config(Behaviour::Hold, 100, RunLimit::UntilStopped))
            .unwrap();
        std::thread::sleep(Duration::from_millis(30));
        engine.stop_run().unwrap();
        assert_eq!(
            mock.events().iter().map(|(e, _)| *e).collect::<Vec<_>>(),
            vec![MockEvent::Press, MockEvent::Release]
        );
        assert_eq!(engine.state(), RunState::Idle);
    }

    #[test]
    fn drop_releases_a_held_button() {
        let _serial = lock_ignore_poison(&TEST_LOCK);
        let mock = MockPointer::default();
        let mut engine = Engine::new(mock.clone());
        engine
            .start_run(&config(Behaviour::Hold, 100, RunLimit::UntilStopped))
            .unwrap();
        std::thread::sleep(Duration::from_millis(20));
        drop(engine);
        assert!(mock.balanced(), "drop left the button pressed");
    }

    #[test]
    fn panic_in_the_backend_releases_the_button() {
        let _serial = lock_ignore_poison(&TEST_LOCK);
        let mock = MockPointer {
            panic_on_press: Some(3),
            ..MockPointer::default()
        };
        let mut engine = Engine::new(mock.clone());
        engine
            .start_run(&config(Behaviour::Repeat, 5, RunLimit::UntilStopped))
            .unwrap();
        wait_for_idle(&engine);
        assert!(mock.balanced(), "panic left the button pressed");
        assert_eq!(mock.press_times().len(), 3);
    }

    #[test]
    fn sigterm_releases_a_held_button() {
        let _serial = lock_ignore_poison(&TEST_LOCK);
        install_signal_hook(false).unwrap();
        let mock = MockPointer::default();
        let mut engine = Engine::new(mock.clone());
        engine
            .start_run(&config(Behaviour::Hold, 100, RunLimit::UntilStopped))
            .unwrap();
        std::thread::sleep(Duration::from_millis(20));
        signal_hook::low_level::raise(signal_hook::consts::SIGTERM).unwrap();
        wait_for_idle(&engine);
        assert!(mock.balanced(), "SIGTERM left the button pressed");
    }

    #[test]
    fn runtime_cap_ends_a_repeat_run_on_its_own() {
        let _serial = lock_ignore_poison(&TEST_LOCK);
        let mock = MockPointer::default();
        let mut engine = Engine::new(mock.clone());
        engine
            .start_run(&config(
                Behaviour::Repeat,
                10,
                RunLimit::For(RunDuration::from_millis(35)),
            ))
            .unwrap();
        wait_for_idle(&engine);
        let presses = mock.press_times().len();
        assert!(
            (3..=5).contains(&presses),
            "{presses} presses for a 35 ms cap"
        );
        assert!(mock.balanced());
    }

    #[test]
    fn hold_for_a_duration_releases_on_its_own() {
        let _serial = lock_ignore_poison(&TEST_LOCK);
        let mock = MockPointer::default();
        let mut engine = Engine::new(mock.clone());
        engine
            .start_run(&config(
                Behaviour::Hold,
                100,
                RunLimit::For(RunDuration::from_millis(50)),
            ))
            .unwrap();
        wait_for_idle(&engine);
        let events = mock.events();
        assert_eq!(
            events.iter().map(|(e, _)| *e).collect::<Vec<_>>(),
            vec![MockEvent::Press, MockEvent::Release]
        );
        let held_for = events[1].1 - events[0].1;
        assert!(
            held_for >= Duration::from_millis(45),
            "held only {held_for:?}"
        );
    }

    #[test]
    fn starting_twice_is_an_error() {
        let _serial = lock_ignore_poison(&TEST_LOCK);
        let mut engine = Engine::new(MockPointer::default());
        engine
            .start_run(&config(Behaviour::Hold, 100, RunLimit::UntilStopped))
            .unwrap();
        assert!(matches!(
            engine.start_run(&Config::default()),
            Err(EngineError::AlreadyActive)
        ));
        engine.stop_run().unwrap();
    }

    #[test]
    fn a_hundred_rapid_toggles_leave_nothing_pressed_or_leaked() {
        let _serial = lock_ignore_poison(&TEST_LOCK);
        let mock = MockPointer::default();
        let mut engine = Engine::new(mock.clone());
        let cfg = config(Behaviour::Hold, 100, RunLimit::UntilStopped);
        for _ in 0..100 {
            engine.start_run(&cfg).unwrap();
            engine.stop_run().unwrap();
        }
        assert!(mock.balanced(), "rapid toggles left a button pressed");
        assert_eq!(engine.state(), RunState::Idle);
        assert!(engine.worker.is_none(), "worker thread leaked");
    }

    #[test]
    fn observer_sees_active_then_idle() {
        let _serial = lock_ignore_poison(&TEST_LOCK);
        let seen: Arc<Mutex<Vec<RunState>>> = Arc::default();
        let mut engine = Engine::new(MockPointer::default());
        let sink = Arc::clone(&seen);
        engine.set_observer(move |state| lock_ignore_poison(&sink).push(state));
        engine
            .start_run(&config(Behaviour::Hold, 100, RunLimit::UntilStopped))
            .unwrap();
        engine.stop_run().unwrap();
        assert_eq!(
            *lock_ignore_poison(&seen),
            vec![RunState::Active, RunState::Idle]
        );
    }
}
