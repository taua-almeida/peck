//! Production pointer emission over `zwlr_virtual_pointer_v1`, the path
//! chosen in ADR-001.
//!
//! This module only emits button events at the current cursor position —
//! peck never moves the pointer and never records positions.

use std::time::Instant;

use peck_core::MouseButton;
use wayland_client::globals::{BindError, GlobalError, GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_pointer::ButtonState;
use wayland_client::protocol::wl_registry;
use wayland_client::{ConnectError, Connection, Dispatch, DispatchError, EventQueue, QueueHandle};
use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1;
use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1;

/// Linux evdev button codes, the currency of `wl_pointer.button`.
const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;

/// Errors from the Wayland emission path.
#[derive(Debug, thiserror::Error)]
pub enum PointerError {
    #[error("cannot connect to the Wayland display: {0}")]
    Connect(#[from] ConnectError),
    #[error("Wayland registry error: {0}")]
    Registry(#[from] GlobalError),
    #[error("compositor does not advertise zwlr_virtual_pointer_manager_v1: {0}")]
    Unsupported(#[from] BindError),
    #[error("Wayland dispatch error: {0}")]
    Dispatch(#[from] DispatchError),
    #[error("Wayland connection error: {0}")]
    Backend(#[from] wayland_client::backend::WaylandError),
}

/// What the click engine needs from an emission backend. Implemented by
/// [`WaylandPointer`] for real use and by mocks in engine tests.
pub trait Pointer: Send {
    fn press(&mut self, button: MouseButton) -> Result<(), PointerError>;
    fn release(&mut self, button: MouseButton) -> Result<(), PointerError>;
}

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

/// A virtual pointer device on the default seat.
pub struct WaylandPointer {
    conn: Connection,
    queue: EventQueue<App>,
    app: App,
    pointer: ZwlrVirtualPointerV1,
    started: Instant,
}

impl WaylandPointer {
    /// Connects to `$WAYLAND_DISPLAY` and creates the virtual pointer.
    pub fn connect() -> Result<Self, PointerError> {
        let conn = Connection::connect_to_env()?;
        let (globals, queue) = registry_queue_init::<App>(&conn)?;
        let qh = queue.handle();
        let manager: ZwlrVirtualPointerManagerV1 = globals.bind(&qh, 1..=2, ())?;
        let pointer = manager.create_virtual_pointer(None, &qh, ());
        let mut backend = Self {
            conn,
            queue,
            app: App,
            pointer,
            started: Instant::now(),
        };
        backend.sync()?;
        Ok(backend)
    }

    fn timestamp_ms(&self) -> u32 {
        u32::try_from(self.started.elapsed().as_millis()).unwrap_or(u32::MAX)
    }

    /// Blocks until the compositor has processed everything sent so far.
    fn sync(&mut self) -> Result<(), PointerError> {
        self.queue.roundtrip(&mut self.app)?;
        Ok(())
    }

    fn button(&mut self, button: MouseButton, state: ButtonState) -> Result<(), PointerError> {
        let code = match button {
            MouseButton::Left => BTN_LEFT,
            MouseButton::Right => BTN_RIGHT,
        };
        self.pointer.button(self.timestamp_ms(), code, state);
        self.pointer.frame();
        self.conn.flush()?;
        Ok(())
    }
}

impl Pointer for WaylandPointer {
    fn press(&mut self, button: MouseButton) -> Result<(), PointerError> {
        self.button(button, ButtonState::Pressed)
    }

    /// Releases are the safety-critical half: after flushing, this blocks on
    /// a roundtrip so a successful return means the compositor has really
    /// processed the release (ADR-001: the compositor never cleans up for
    /// us).
    fn release(&mut self, button: MouseButton) -> Result<(), PointerError> {
        self.button(button, ButtonState::Released)?;
        self.sync()
    }
}
