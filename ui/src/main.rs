//! peck — a personal autoclicker for Wayland. GTK4 entry point.
//!
//! Owned by node N8; later nodes were granted the minimal wiring here:
//! N9 the tray runtime, N10 the card mounting, N11 the shortcuts card,
//! app actions, and shutdown cleanup, N12 the overflow menu and tray-card
//! hooks, N13 the engine controller and signal-release installation.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::prelude::*;
use gtk4 as gtk;
use peck_ui::cards::SharedConfig;
use peck_ui::cards::tray::TrayHooks;
use peck_ui::{cards, menu, state, theme, tray, window};

fn main() -> gtk::glib::ExitCode {
    // Guardian child mode: never touches GTK (N14, ADR-001).
    if std::env::args().any(|arg| arg == peck_backend::GUARDIAN_ARG) {
        peck_backend::guardian_main();
    }
    if let Err(error) = peck_backend::install_signal_release() {
        eprintln!("peck: signal handlers not installed: {error}");
    }
    let app = gtk::Application::builder()
        .application_id("org.peck.peck")
        .build();
    app.connect_startup(|_| {
        if let Err(reason) = theme::install() {
            eprintln!("peck: css provider not installed: {reason}");
        }
    });
    app.connect_activate(|app| {
        // A second launch activates the primary instance: surface it.
        if let Some(window) = app.active_window() {
            window.present();
            return;
        }
        let shell = window::build(app);
        let config_path = peck_core::config_io::default_path();
        let shared = SharedConfig::new(peck_core::config_io::load(&config_path), config_path);
        let config = shared.get();

        cards::action::build(&shell.action_card, &shared);
        cards::timing::build(&shell.timing_card, &shared);
        let shortcuts_cleanup =
            cards::shortcuts::build(&shell.shortcuts_card, &shell.shortcut_hint, &shared);
        menu::install(app, &shell.window, &shell.overflow_button);

        let close_to_tray = Rc::new(Cell::new(config.tray.close_to_tray));
        tray::wire_close_to_tray(&shell.window, Rc::clone(&close_to_tray));

        let tray_slot: Rc<RefCell<Option<tray::Tray>>> = Rc::new(RefCell::new(None));
        let controller = state::wire(&shell, &shared, Rc::clone(&tray_slot));

        {
            let controller = Rc::clone(&controller);
            app.connect_shutdown(move |_| {
                controller.stop();
                shortcuts_cleanup.clear();
            });
        }

        // Quit action for the menus and clean scripted exit.
        let quit_action = gtk::gio::SimpleAction::new("quit", None);
        {
            let app = app.clone();
            quit_action.connect_activate(move |_, _| app.quit());
        }
        app.add_action(&quit_action);

        // App actions: the targets of the Hyprland binds (N11/ADR-002).
        for name in ["toggle", "start", "stop"] {
            let action = gtk::gio::SimpleAction::new(name, None);
            let controller = Rc::clone(&controller);
            action.connect_activate(move |action, _| match action.name().as_str() {
                "start" => controller.start(),
                "stop" => controller.stop(),
                _ => controller.toggle(),
            });
            app.add_action(&action);
        }

        // Tray runtime: spawn/drop on demand so the Show-tray-icon switch
        // works with no restart (N12).
        let spawn_tray: Rc<dyn Fn() -> bool> = Rc::new({
            let tray_slot = Rc::clone(&tray_slot);
            let window = shell.window.clone();
            let app = app.clone();
            let controller = Rc::clone(&controller);
            move || {
                if tray_slot.borrow().is_some() {
                    return true;
                }
                let (sender, receiver) = async_channel::unbounded::<tray::TrayEvent>();
                match tray::Tray::spawn(move |event| {
                    let _ = sender.send_blocking(event);
                }) {
                    Ok(item) => {
                        *tray_slot.borrow_mut() = Some(item);
                        let window = window.clone();
                        let app = app.clone();
                        let controller = Rc::clone(&controller);
                        gtk::glib::MainContext::default().spawn_local(async move {
                            while let Ok(event) = receiver.recv().await {
                                match event {
                                    tray::TrayEvent::Toggle => controller.toggle(),
                                    tray::TrayEvent::ShowWindow => window.present(),
                                    tray::TrayEvent::About => menu::show_about(&window),
                                    tray::TrayEvent::Quit => app.quit(),
                                }
                            }
                        });
                        true
                    }
                    Err(error) => {
                        eprintln!("peck: tray unavailable: {error}");
                        false
                    }
                }
            }
        });
        let drop_tray: Rc<dyn Fn()> = Rc::new({
            let tray_slot = Rc::clone(&tray_slot);
            move || {
                if let Some(item) = tray_slot.borrow_mut().take() {
                    item.shutdown();
                }
            }
        });

        if config.tray.show_icon {
            let _ = spawn_tray();
        }

        cards::tray::build(
            &shell.tray_card,
            &shared,
            TrayHooks {
                show: Box::new({
                    let spawn_tray = Rc::clone(&spawn_tray);
                    move || spawn_tray()
                }),
                hide: Box::new({
                    let drop_tray = Rc::clone(&drop_tray);
                    move || drop_tray()
                }),
                close_to_tray: Rc::clone(&close_to_tray),
            },
        );

        if config.tray.start_minimized && tray_slot.borrow().is_some() {
            // Keep running without a visible window; the tray brings it back.
            std::mem::forget(app.hold());
        } else {
            shell.window.present();
        }
    });
    app.run()
}
