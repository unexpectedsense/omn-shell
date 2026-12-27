//! The control socket: one connection per command, driving every display together.

use crate::runtime::{ipc::protocol, overlays::BarGroup};

/// Serves the socket at [`protocol::path`], or logs why it cannot.
pub(crate) fn serve(group: BarGroup) {
    // One socket for every display: the group hides and shows every selected display together,
    // keeps the manual flag separate from the monitor mask, and owns the fade/unmap ticket that
    // cancels a stale unmap after a quick show. The group also feeds the sampler demand gate, so
    // the socket no longer talks to the provider directly.
    let Some(path) = protocol::path() else {
        return;
    };
    let apply = move |command: protocol::Command| match command {
        protocol::Command::Show => group.show(),
        protocol::Command::Hide => group.hide(),
        // `serve` resolves `Toggle` itself, so it never arrives here.
        protocol::Command::Toggle | protocol::Command::Status => {}
    };
    if let Err(err) = protocol::serve(&path, apply) {
        eprintln!("omn-bar: no control socket at {}: {err}", path.display());
    }
}
