//! The control socket: one connection per command, driving every display together.

use crate::{modules::usage, runtime::{ipc::protocol, overlays::BarGroup}};

/// Serves the socket at [`protocol::path`], or logs why it cannot.
pub(crate) fn serve(group: BarGroup, usage_commands: usage::provider::Commands) {
    // One socket for every display: the group hides and shows every selected display together,
    // keeps the manual flag separate from the monitor mask, and owns the fade/unmap ticket that
    // cancels a stale unmap after a quick show.
    let Some(path) = protocol::path() else {
        return;
    };
    let usage_commands = usage_commands.clone();
    let apply = move |command: protocol::Command| match command {
        protocol::Command::Show => {
            usage_commands.command(usage::provider::Command::Shown);
            group.show();
        }
        protocol::Command::Hide => {
            usage_commands.command(usage::provider::Command::Hidden);
            group.hide();
        }
        // `serve` resolves `Toggle` itself, so it never arrives here.
        protocol::Command::Toggle | protocol::Command::Status => {}
    };
    if let Err(err) = protocol::serve(&path, apply) {
        eprintln!("omn-bar: no control socket at {}: {err}", path.display());
    }
}
