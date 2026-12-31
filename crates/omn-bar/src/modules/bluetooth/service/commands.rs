//! UI commands for the Bluetooth provider and the cheap cloneable sender.
//!
//! No Rune imports live here: this is the pure service layer.

use std::sync::mpsc::{self, Receiver, Sender};

use crate::modules::bluetooth::service::agent::PromptAnswer;
use crate::modules::bluetooth::service::model::{AdapterId, DeviceId};

/// Everything the panel asks the provider to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    SelectAdapter(AdapterId),
    SetPowered(bool),
    SetDiscoverable(bool),
    SetPairable(bool),
    SetScanning(bool),
    Connect(DeviceId),
    Disconnect(DeviceId),
    Pair(DeviceId),
    SetTrusted { device: DeviceId, trusted: bool },
    RemoveDevice(DeviceId),
    AnswerPrompt { id: u64, answer: PromptAnswer },
    AnswerTransfer { id: u64, accept: bool },
    CancelTransfer(String),
    DismissTransfer(String),
    DismissError,
    /// Shuts the provider down; normally sent by [`crate::modules::bluetooth::provider::Handle::stop`].
    Stop,
}

/// A cloneable handle the UI uses to enqueue commands.
#[derive(Clone)]
pub struct Commands(Sender<Command>);

impl Commands {
    pub fn command(&self, command: Command) {
        drop(self.0.send(command));
    }

    /// A sender whose receiver is already gone, for headless scenes and tests.
    pub fn detached() -> Self {
        let (sender, receiver) = mpsc::channel();
        drop(receiver);
        Commands(sender)
    }

    pub(crate) fn sender(&self) -> Sender<Command> {
        self.0.clone()
    }
}

pub fn channel() -> (Commands, Receiver<Command>) {
    let (sender, receiver) = mpsc::channel();
    (Commands(sender), receiver)
}
