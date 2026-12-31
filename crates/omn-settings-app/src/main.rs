//! `omn-settings-app`: the shared settings window for the shell's bar and dock.
//!
//! Running with no arguments opens one centred, floating, borderless glass window around
//! 720 × 480 pt, starting on the Dock page (the shared monitor selection). The Bar page carries
//! the popup border switch and the language dropdown, and the Bluetooth page edits the completed
//! transfer downloads folder and opener. Every change applies immediately through a save worker;
//! no frame or press reads or writes a file.
//!
//! A second invocation sends `focus` over the short-lived activation socket at
//! `$OMN_SETTINGS_SOCKET`, else `$XDG_RUNTIME_DIR/omn-settings.sock`; when the running window
//! answers, the second process exits 0 and the first focuses its window. `omn-settings-app focus`
//! sends the same request explicitly (exit 1 when no window is listening, 2 for unknown verbs).
//!
//! ```sh
//! cargo run -p omn-settings-app
//! omn-settings-app focus
//! ```

#![forbid(unsafe_code)]

mod app;
mod icons;
mod previews;
mod socket;
mod theme;
mod view;
mod worker;

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use rune::{AnyWindowSpec, App as RuneApp, AppSpec, RunOptions, WindowHandle, WindowOptions, WindowSpec};

use app::{App, DisplayInfo, HEIGHT, WIDTH};

/// The activation target: the window handle captured from `on_created`, plus one pending focus
/// request that arrived before the window existed.
#[derive(Default)]
pub(crate) struct FocusState {
    handle: Mutex<Option<WindowHandle>>,
    pending: AtomicBool,
}

impl FocusState {
    pub(crate) fn focus(&self) {
        let guard = self
            .handle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(handle) = guard.as_ref() {
            handle.focus();
        } else {
            self.pending.store(true, Ordering::SeqCst);
        }
    }

    pub(crate) fn attach(&self, handle: WindowHandle) {
        let pending = self.pending.swap(false, Ordering::SeqCst);
        {
            let mut guard = self
                .handle
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *guard = Some(handle.clone());
        }
        if pending {
            handle.focus();
        }
    }
}

const ABOUT: &str = "The shared settings window for the bar and dock.";

const HELP: &str = "\
Usage:
  omn-settings-app
  omn-settings-app [COMMAND]
  omn-settings-app [OPTIONS]

No command opens the settings window.

Commands:
  focus      Focus the running settings window
  help       Show this help
  version    Show the version

Options:
  -h, --help       Show this help (also: help)
  -v, --version    Show the version (also: version)

Environment:
  OMN_SETTINGS_SOCKET  Activation socket (default: $XDG_RUNTIME_DIR/omn-settings.sock)
";

fn main() {
    if omn_config::cli::handle_meta("omn-settings-app", env!("CARGO_PKG_VERSION"), ABOUT, HELP) {
        return;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(first) = args.first().filter(|arg| !arg.starts_with('-')) {
        std::process::exit(socket::client_mode(first));
    }
    let tooling = !args.is_empty();
    if !tooling && socket::focus_existing() {
        return;
    }
    let focus = std::sync::Arc::new(FocusState::default());
    if !tooling {
        let target = std::sync::Arc::clone(&focus);
        socket::start(move || target.focus());
    }
    rune::run_windows_with(RunOptions { accessory: true }, move |displays| {
        let infos: Vec<DisplayInfo> = displays
            .iter()
            .map(DisplayInfo::from_display)
            .collect();
        let (state, warnings) = App::load(infos);
        for warning in warnings {
            eprintln!("omn-settings-app: {warning}");
        }
        let rune_app = RuneApp::new(AppSpec {
            scenes: previews::SCENES,
            on_key: Some(app::on_key),
            ..AppSpec::new("Settings", (WIDTH, HEIGHT), previews::preview_init, view::view)
        });
        let handle = rune_app.handle();
        let shared_generation = std::sync::Arc::clone(&state.shared_generation);
        let created_focus = std::sync::Arc::clone(&focus);
        let window = WindowSpec::from_app("omn-settings-app", rune_app)
            .state(state)
            .options(WindowOptions {
                transparent: true,
                borderless: true,
                resizable: false,
                min_size: Some((WIDTH, HEIGHT)),
                max_size: Some((WIDTH, HEIGHT)),
                ..Default::default()
            })
            .float_on_open()
            .centered()
            // Stable app id so existing compositor rules (and the dock's settings-window
            // detection) keep matching after the crate/binary rename.
            .app_id("omn-settings")
            .on_created(move |window_handle| created_focus.attach(window_handle));
        worker::start(&handle, shared_generation);
        let windows: Vec<AnyWindowSpec> = vec![window.into()];
        windows
    });
}
