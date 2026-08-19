//! Card content modules (nodes N10–N12) and the shared config handle they
//! bind to. This file is wiring scaffolding only; each card's behaviour
//! lives in its own module.

pub mod action;
pub mod shortcuts;
pub mod timing;
pub mod tray;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use peck_core::Config;

/// The one mutable [`Config`] the cards edit. Every `update` persists to
/// disk (atomic, N6) and notifies subscribers so cards stay in sync
/// without referencing each other.
#[derive(Clone)]
pub struct SharedConfig {
    inner: Rc<Inner>,
}

type Listener = Box<dyn Fn(&Config)>;

struct Inner {
    config: RefCell<Config>,
    path: PathBuf,
    listeners: RefCell<Vec<Listener>>,
}

impl SharedConfig {
    pub fn new(config: Config, path: PathBuf) -> Self {
        Self {
            inner: Rc::new(Inner {
                config: RefCell::new(config),
                path,
                listeners: RefCell::new(Vec::new()),
            }),
        }
    }

    pub fn get(&self) -> Config {
        self.inner.config.borrow().clone()
    }

    /// Mutates the config, saves it, and notifies every subscriber.
    pub fn update(&self, mutate: impl FnOnce(&mut Config)) {
        {
            let mut config = self.inner.config.borrow_mut();
            mutate(&mut config);
        }
        let snapshot = self.get();
        if let Err(error) = peck_core::config_io::save(&self.inner.path, &snapshot) {
            eprintln!("peck: could not save config: {error}");
        }
        for listener in self.inner.listeners.borrow().iter() {
            listener(&snapshot);
        }
    }

    /// Registers a listener; it is NOT called for the initial state.
    pub fn subscribe(&self, listener: impl Fn(&Config) + 'static) {
        self.inner.listeners.borrow_mut().push(Box::new(listener));
    }
}
