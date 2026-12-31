//! Starts the providers that feed the bar and stops the ones that own a child process.

use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};

use rune::OverlayHandle;

use crate::{Bar, modules::audio, modules::battery, modules::bluetooth, modules::network, modules::usage};
use crate::modules::audio::panel::State as SoundState;
use crate::modules::bluetooth::panel::State as BluetoothState;

/// Starts one provider for the whole process: the battery changes every five seconds and the
/// network follows the bus, both off the frame loop.
#[allow(clippy::too_many_arguments)]
pub(super) fn start(
    bars: &[OverlayHandle<Bar>],
    panels: &[OverlayHandle<network::panel::State>],
    sounds: &[OverlayHandle<SoundState>],
    bluetooths: &[OverlayHandle<BluetoothState>],
    network_commands: &network::provider::Commands,
    provider_rx: Receiver<network::provider::Message>,
    interest: &network::provider::Interest,
    audio_commands: &audio::provider::Commands,
    audio_rx: Receiver<audio::provider::Message>,
    audio_slot: &Arc<Mutex<Option<audio::provider::Handle>>>,
    usage_commands: &usage::provider::Commands,
    usage_rx: Receiver<usage::provider::Command>,
    usage_slot: &Arc<Mutex<Option<usage::provider::Handle>>>,
    bluetooth_commands: &bluetooth::provider::Commands,
    bluetooth_rx: Receiver<bluetooth::provider::Command>,
    bluetooth_slot: &Arc<Mutex<Option<bluetooth::provider::Handle>>>,
) {
    battery::watch(bars.to_vec());
    network::provider::spawn(
        bars.to_vec(),
        panels.to_vec(),
        network_commands.clone(),
        provider_rx,
        interest.clone(),
    );
    let handle = audio::provider::spawn(
        bars.to_vec(),
        sounds.to_vec(),
        audio_commands.clone(),
        audio_rx,
    );
    if let Ok(mut slot) = audio_slot.lock() {
        *slot = Some(handle);
    }
    let handle = usage::provider::spawn(bars.to_vec(), usage_commands.clone(), usage_rx);
    if let Ok(mut slot) = usage_slot.lock() {
        *slot = Some(handle);
    }
    // Opening BlueZ touches D-Bus; the provider thread does it and publishes
    // `backend_unavailable` if it fails, so the UI thread never blocks on it.
    let download_dir = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Downloads");
    let handle = bluetooth::provider::spawn(
        bluetooths.to_vec(),
        download_dir,
        Box::new(|| {
            bluetooth::service::bluez::Bluez::open().map(|backend| {
                Box::new(backend) as Box<dyn bluetooth::service::backend::Backend>
            })
        }),
        bluetooth_commands.clone(),
        bluetooth_rx,
    );
    if let Ok(mut slot) = bluetooth_slot.lock() {
        *slot = Some(handle);
    }
}

/// Stops the providers that own a thread or child process, so nothing outlives the bar.
pub(super) fn stop(
    audio: &Arc<Mutex<Option<audio::provider::Handle>>>,
    usage: &Arc<Mutex<Option<usage::provider::Handle>>>,
    bluetooth: &Arc<Mutex<Option<bluetooth::provider::Handle>>>,
) {
    // The `pactl subscribe` child must not outlive the bar.
    if let Ok(mut slot) = audio.lock()
        && let Some(handle) = slot.take()
    {
        handle.stop();
    }
    if let Ok(mut slot) = usage.lock()
        && let Some(handle) = slot.take()
    {
        handle.stop();
    }
    if let Ok(mut slot) = bluetooth.lock()
        && let Some(handle) = slot.take()
    {
        handle.stop();
    }
}
