//! The Bluetooth provider thread, its merged inbox and the panel feed.
//!
//! One process-wide thread owns the backend and the [`ServiceState`]. Backend
//! events, UI commands, agent prompts and worker action results are merged
//! through one inbox so the loop blocks without polling. Blocking BlueZ calls
//! run on short-lived worker threads, leaving the loop free to answer pairing
//! prompts and apply property signals while `Pair` or `Connect` is in flight.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};

use rune::OverlayHandle;

use crate::modules::bluetooth::panel;
pub use crate::modules::bluetooth::service::commands::{Command, Commands, channel};
use crate::modules::bluetooth::service::agent::{
    AgentClient, AgentEvent, AgentHost, AgentPrompt,
};
use crate::modules::bluetooth::service::backend::{
    AdapterProperty, Backend, BackendEvent, DeviceCall,
};
use crate::modules::bluetooth::service::model::{ActionError, AdapterId, DeviceId};
use crate::modules::bluetooth::service::obex::{
    DownloadsProvider, ObexClient, ObexEvent, ObexHost, TransferAnswer, obex_channels_with,
};
pub use crate::modules::bluetooth::service::state::PanelData;
use crate::modules::bluetooth::service::state::{Action, ServiceState};

/// The shared backend handle: worker threads lock it only around the blocking
/// BlueZ call they perform.
type SharedBackend = Arc<Mutex<Box<dyn Backend>>>;

/// One inbox for commands, backend events, agent prompts and action results.
enum Inbox {
    Command(Command),
    Event(BackendEvent),
    Prompt(AgentPrompt),
    PromptCanceled(Vec<u64>),
    Obex(ObexEvent),
    ActionResult {
        seq: u64,
        action: Action,
        result: Result<(), ActionError>,
    },
}

/// Identifies the latest action per target/category so late or duplicate
/// worker results can be ignored.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum ActionKey {
    AdapterProperty(AdapterId, u8),
    Discovery(AdapterId),
    Connection(DeviceId),
    Pairing(DeviceId),
    Trust(DeviceId),
    Remove(DeviceId),
}

fn property_tag(property: AdapterProperty) -> u8 {
    match property {
        AdapterProperty::Powered => 0,
        AdapterProperty::Discoverable => 1,
        AdapterProperty::Pairable => 2,
    }
}

fn action_key(action: &Action) -> ActionKey {
    match action {
        Action::SetAdapterProperty {
            adapter, property, ..
        } => ActionKey::AdapterProperty(adapter.clone(), property_tag(*property)),
        Action::StartDiscovery(adapter) | Action::StopDiscovery(adapter) => {
            ActionKey::Discovery(adapter.clone())
        }
        Action::DeviceCall { device, call } => match call {
            DeviceCall::Connect | DeviceCall::Disconnect => ActionKey::Connection(device.clone()),
            DeviceCall::Pair => ActionKey::Pairing(device.clone()),
        },
        Action::SetTrusted { device, .. } => ActionKey::Trust(device.clone()),
        Action::RemoveDevice { device, .. } => ActionKey::Remove(device.clone()),
    }
}

fn lock_backend(backend: &SharedBackend) -> MutexGuard<'_, Box<dyn Backend>> {
    backend.lock().unwrap_or_else(|poison| poison.into_inner())
}

fn run_action(backend: &mut dyn Backend, action: &Action) -> Result<(), ActionError> {
    match action {
        Action::SetAdapterProperty {
            adapter,
            property,
            value,
            ..
        } => backend.set_adapter_property(adapter, *property, *value),
        Action::StartDiscovery(adapter) => backend.start_discovery(adapter),
        Action::StopDiscovery(adapter) => backend.stop_discovery(adapter),
        Action::DeviceCall { device, call } => backend.device_call(device, *call),
        Action::SetTrusted { device, trusted } => backend.set_trusted(device, *trusted),
        Action::RemoveDevice { adapter, device } => backend.remove_device(adapter, device),
    }
}

/// Opens the backend on the provider thread (never on the UI thread).
pub type BackendFactory =
    Box<dyn FnOnce() -> Result<Box<dyn Backend>, ActionError> + Send>;

struct Provider {
    panels: Vec<OverlayHandle<panel::State>>,
    backend: Option<SharedBackend>,
    events: Sender<BackendEvent>,
    agent: AgentClient,
    obex: ObexClient,
    obex_host: Option<ObexHost>,
    obex_thread: Option<JoinHandle<()>>,
    inbox: Sender<Inbox>,
    state: ServiceState,
    last_published: Option<PanelData>,
    next_seq: u64,
    latest: HashMap<ActionKey, u64>,
    agent_registered: bool,
    obex_registered: bool,
    #[cfg(test)]
    publish_count: usize,
}

impl Provider {
    fn new(
        panels: Vec<OverlayHandle<panel::State>>,
        downloads: DownloadsProvider,
        backend: Result<Box<dyn Backend>, ActionError>,
        events: Sender<BackendEvent>,
        agent: AgentClient,
        inbox: Sender<Inbox>,
    ) -> Provider {
        let (backend, open_error) = match backend {
            Ok(backend) => (Some(Arc::new(Mutex::new(backend))), None),
            Err(err) => (None, Some(err.to_string())),
        };
        let (obex, obex_host) = obex_channels_with(downloads);
        let mut provider = Provider {
            panels,
            backend,
            events,
            agent,
            obex,
            obex_host: Some(obex_host),
            obex_thread: None,
            inbox,
            state: ServiceState::new(),
            last_published: None,
            next_seq: 0,
            latest: HashMap::new(),
            agent_registered: false,
            obex_registered: false,
            #[cfg(test)]
            publish_count: 0,
        };
        if let Some(err) = open_error {
            provider.state.backend_unavailable(err);
        }
        provider
    }

    /// Subscribes, reads the initial state and registers the pairing agent.
    fn open(&mut self, host: AgentHost) {
        let Some(backend) = self.backend.clone() else {
            self.publish();
            return;
        };
        let subscribed = {
            let mut backend = lock_backend(&backend);
            backend.subscribe(self.events.clone())
        };
        match subscribed {
            Ok(snapshot) => {
                self.state.apply_snapshot(Ok(snapshot));
                let registered = {
                    let mut backend = lock_backend(&backend);
                    backend.register_agent(host)
                };
                match registered {
                    Ok(()) => self.agent_registered = true,
                    Err(err) => self.state.set_error(err.to_string()),
                }
                if let Some(obex_host) = self.obex_host.take() {
                    self.obex_thread =
                        Some(spawn_obex_forwarder(self.obex.clone(), self.inbox.clone()));
                    let registered = {
                        let mut backend = lock_backend(&backend);
                        backend.register_obex_agent(obex_host)
                    };
                    match registered {
                        Ok(()) => self.obex_registered = true,
                        Err(err) => {
                            eprintln!("omn-bar: bluetooth: OBEX agent: {err}");
                            self.state.set_error(format!("OBEX: {err}"));
                        }
                    }
                }
            }
            Err(err) => self.state.apply_snapshot(Err(err)),
        }
        self.publish();
    }

    /// Unregisters the agents and wakes any blocked prompt receiver.
    fn shutdown(&mut self) {
        self.agent.close();
        self.obex.close();
        if self.agent_registered {
            if let Some(backend) = self.backend.clone() {
                let mut backend = lock_backend(&backend);
                if let Err(err) = backend.unregister_agent() {
                    eprintln!("omn-bar: bluetooth: unregister agent: {err}");
                }
            }
            self.agent_registered = false;
        }
        if self.obex_registered {
            if let Some(backend) = self.backend.clone() {
                let mut backend = lock_backend(&backend);
                if let Err(err) = backend.unregister_obex_agent() {
                    eprintln!("omn-bar: bluetooth: unregister OBEX agent: {err}");
                }
            }
            self.obex_registered = false;
        }
        if let Some(thread) = self.obex_thread.take() {
            drop(thread.join());
        }
    }

    fn handle(&mut self, inbox: Inbox) {
        match inbox {
            Inbox::Command(command) => self.command(command),
            Inbox::Event(event) => self.event(event),
            Inbox::Prompt(prompt) => {
                self.state.set_prompt(prompt);
                self.publish();
            }
            Inbox::PromptCanceled(ids) => {
                let mut changed = false;
                for id in ids {
                    changed |= self.state.prompt_canceled(id);
                }
                if changed {
                    self.publish();
                }
            }
            Inbox::Obex(event) => self.obex_event(event),
            Inbox::ActionResult {
                seq,
                action,
                result,
            } => self.action_result(seq, action, result),
        }
    }

    fn event(&mut self, event: BackendEvent) {
        self.state.apply_event(event);
        self.publish();
    }

    fn obex_event(&mut self, event: ObexEvent) {
        match event {
            ObexEvent::Prompt(prompt) => self.state.set_transfer_prompt(prompt),
            ObexEvent::PromptCanceled(ids) => {
                for id in ids {
                    self.state.transfer_prompt_canceled(id);
                }
            }
            ObexEvent::Progress(transfer) => self.state.transfer_progress(transfer),
        }
        self.publish();
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::Stop => {}
            Command::SelectAdapter(id) => {
                self.state.select_adapter(id);
            }
            Command::SetPowered(value) => {
                let action = self.state.set_adapter_property(AdapterProperty::Powered, value);
                self.dispatch_opt(action);
            }
            Command::SetDiscoverable(value) => {
                let action = self
                    .state
                    .set_adapter_property(AdapterProperty::Discoverable, value);
                self.dispatch_opt(action);
            }
            Command::SetPairable(value) => {
                let action = self
                    .state
                    .set_adapter_property(AdapterProperty::Pairable, value);
                self.dispatch_opt(action);
            }
            Command::SetScanning(scanning) => {
                let action = self.state.set_scanning(scanning);
                self.dispatch_opt(action);
            }
            Command::Connect(device) => {
                let action = self.state.connect(&device);
                self.dispatch_opt(action);
            }
            Command::Disconnect(device) => {
                let action = self.state.disconnect(&device);
                self.dispatch_opt(action);
            }
            Command::Pair(device) => {
                let action = self.state.pair(&device);
                self.dispatch_opt(action);
            }
            Command::SetTrusted { device, trusted } => {
                let action = self.state.set_trusted(&device, trusted);
                self.dispatch_opt(action);
            }
            Command::RemoveDevice(device) => {
                let action = self.state.remove_device(&device);
                self.dispatch_opt(action);
            }
            Command::AnswerPrompt { id, answer } => {
                // Even when BlueZ already canceled/released the prompt, clear a
                // matching local prompt so a stale modal cannot stick.
                let _ = self.agent.answer(id, answer);
                self.state.prompt_answered(id);
            }
            Command::AnswerTransfer { id, accept } => {
                let answer = if accept {
                    TransferAnswer::Accept
                } else {
                    TransferAnswer::Reject
                };
                if let Some(prompt) = self.state.take_transfer_prompt(id) {
                    if self.obex.answer(id, answer) && accept {
                        self.state.transfer_queued(&prompt);
                    }
                }
            }
            Command::CancelTransfer(path) => {
                if self.state.cancel_transfer(&path) {
                    if let Err(err) = self.obex.cancel_transfer(&path) {
                        eprintln!("omn-bar: bluetooth: OBEX cancel: {err}");
                        self.state.set_error(err.to_string());
                    }
                }
            }
            Command::DismissTransfer(path) => {
                self.state.dismiss_transfer(&path);
            }
            Command::DismissError => self.state.dismiss_error(),
        }
        self.publish();
    }

    fn action_result(&mut self, seq: u64, action: Action, result: Result<(), ActionError>) {
        let key = action_key(&action);
        if self.latest.get(&key).copied() != Some(seq) {
            return;
        }
        self.latest.remove(&key);
        match result {
            Ok(()) => self.state.action_succeeded(&action),
            Err(err) => {
                eprintln!("omn-bar: bluetooth: {err}");
                self.state.action_failed(&action, err);
            }
        }
        self.publish();
    }

    fn dispatch_opt(&mut self, action: Option<Action>) {
        if let Some(action) = action {
            self.dispatch(action);
        }
    }

    fn dispatch(&mut self, action: Action) -> u64 {
        self.next_seq += 1;
        let seq = self.next_seq;
        let Some(backend) = self.backend.clone() else {
            return seq;
        };
        self.latest.insert(action_key(&action), seq);
        let inbox = self.inbox.clone();
        thread::spawn(move || {
            let result = {
                let mut guard = lock_backend(&backend);
                run_action(&mut **guard, &action)
            };
            drop(inbox.send(Inbox::ActionResult {
                seq,
                action,
                result,
            }));
        });
        seq
    }

    /// Hands the latest snapshot to every display overlay, only when it changed.
    fn publish(&mut self) {
        let next = self.state.snapshot();
        if self.last_published.as_ref() == Some(&next) {
            return;
        }
        self.last_published = Some(next.clone());
        for panel in &self.panels {
            let next = next.clone();
            panel.update_if(move |state, _| state.apply(next));
        }
        #[cfg(test)]
        {
            self.publish_count += 1;
        }
    }
}

/// Keeps the provider thread stoppable so the bar can stop it before exiting.
pub struct Handle {
    commands: Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Handle {
    /// Unregisters the pairing agent and joins the provider thread.
    pub fn stop(mut self) {
        drop(self.commands.send(Command::Stop));
        if let Some(thread) = self.thread.take() {
            drop(thread.join());
        }
    }
}

/// Forwards the one ordered agent event stream (prompts and cancelations) into
/// the provider's merged inbox. Keeping one channel and one thread preserves the
/// order BlueZ produced: a cancellation can never overtake an earlier prompt.
fn spawn_agent_forwarder(client: AgentClient, agent_tx: Sender<Inbox>) -> JoinHandle<()> {
    thread::spawn(move || {
        while let Ok(event) = client.recv_blocking() {
            let inbox = match event {
                AgentEvent::Prompt(prompt) => Inbox::Prompt(prompt),
                AgentEvent::Canceled(ids) => Inbox::PromptCanceled(ids),
            };
            if agent_tx.send(inbox).is_err() {
                break;
            }
        }
    })
}

/// Forwards the ordered OBEX prompt/progress events into the provider inbox.
fn spawn_obex_forwarder(client: ObexClient, inbox: Sender<Inbox>) -> JoinHandle<()> {
    thread::spawn(move || {
        while let Ok(event) = client.recv_blocking() {
            if inbox.send(Inbox::Obex(event)).is_err() {
                break;
            }
        }
    })
}

impl Drop for Provider {
    fn drop(&mut self) {
        self.obex.close();
    }
}

/// Starts the Bluetooth provider, its signal/agent forwarders and worker
/// threads. The backend is opened on the provider thread; an open failure is
/// published as `backend_unavailable` rather than stopping the thread. The
/// sender is cloned into [`Handle`] for shutdown.
pub fn spawn(
    panels: Vec<OverlayHandle<panel::State>>,
    downloads: DownloadsProvider,
    backend: BackendFactory,
    commands: Commands,
    rx: Receiver<Command>,
) -> Handle {
    let (inbox_tx, inbox_rx) = mpsc::channel::<Inbox>();

    let (events_tx, events_rx) = mpsc::channel::<BackendEvent>();
    let event_tx = inbox_tx.clone();
    thread::spawn(move || {
        while let Ok(event) = events_rx.recv() {
            if event_tx.send(Inbox::Event(event)).is_err() {
                break;
            }
        }
    });

    let command_tx = inbox_tx.clone();
    let command_thread = thread::spawn(move || {
        while let Ok(command) = rx.recv() {
            let stop = matches!(command, Command::Stop);
            if command_tx.send(Inbox::Command(command)).is_err() {
                break;
            }
            if stop {
                break;
            }
        }
    });

    let (agent_client, agent_host) = crate::modules::bluetooth::service::agent::agent_channels();
    let agent_thread = spawn_agent_forwarder(agent_client.clone(), inbox_tx.clone());

    let sender = commands.sender();
    let thread = thread::spawn(move || {
        let backend = backend();
        let mut provider = Provider::new(panels, downloads, backend, events_tx, agent_client, inbox_tx);
        provider.open(agent_host);
        loop {
            match inbox_rx.recv() {
                Ok(Inbox::Command(Command::Stop)) | Err(_) => break,
                Ok(inbox) => provider.handle(inbox),
            }
        }
        provider.shutdown();
        drop(agent_thread.join());
        drop(command_thread.join());
    });

    Handle {
        commands: sender,
        thread: Some(thread),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::disallowed_methods)]

    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::{Arc, Condvar, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    use super::*;
    use crate::modules::bluetooth::service::agent::{
        AgentClient, AgentError, AgentHost, AgentPrompt, AgentPromptKind, PromptAnswer,
        agent_channels,
    };
    use crate::modules::bluetooth::service::backend::{
        AdapterProperty, Backend, BackendEvent, DeviceCall, Snapshot,
    };
    use crate::modules::bluetooth::service::commands::{Command, channel};
    use crate::modules::bluetooth::service::fake::{FakeBackend, FakeCall};
    use crate::modules::bluetooth::service::model::{
        ActionError, Adapter, AdapterId, Device, DeviceId, DeviceKind,
    };

    const TIMEOUT: Duration = Duration::from_secs(2);
    const ADAPTER: &str = "/org/bluez/hci0";
    const DEVICE: &str = "/org/bluez/hci0/dev_11";

    fn adapter(powered: bool) -> Adapter {
        Adapter {
            id: ADAPTER.to_owned(),
            name: "host".to_owned(),
            alias: "Host".to_owned(),
            address: "AA:BB:CC:DD:EE:FF".to_owned(),
            powered,
            discovering: false,
            discoverable: false,
            pairable: false,
        }
    }

    fn device(connected: bool, paired: bool) -> Device {
        Device {
            id: DEVICE.to_owned(),
            adapter_id: ADAPTER.to_owned(),
            name: Some("Headphones".to_owned()),
            alias: None,
            address: "11:22:33:44:55:66".to_owned(),
            kind: DeviceKind::Headphones,
            connected,
            paired,
            bonded: false,
            trusted: false,
            blocked: false,
            legacy_pairing: false,
            rssi: None,
            battery: None,
            uuids: Vec::new(),
            connecting: false,
            pairing: false,
        }
    }

    fn snapshot() -> Snapshot {
        Snapshot {
            adapters: vec![adapter(true)],
            devices: vec![device(false, false)],
        }
    }

    fn wait_until(mut condition: impl FnMut() -> bool, what: &str) {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            if condition() {
                return;
            }
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            thread::sleep(Duration::from_millis(2));
        }
    }

    fn recv_prompt(client: &AgentClient) -> AgentPrompt {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            match client.try_recv() {
                Ok(AgentEvent::Prompt(prompt)) => return prompt,
                Ok(AgentEvent::Canceled(_)) => {}
                Err(async_channel::TryRecvError::Empty) => {
                    assert!(Instant::now() < deadline, "timed out waiting for prompt");
                    thread::sleep(Duration::from_millis(2));
                }
                Err(async_channel::TryRecvError::Closed) => panic!("agent channel closed"),
            }
        }
    }

    fn test_downloads() -> DownloadsProvider {
        Arc::new(|| std::path::PathBuf::from("/tmp/omn-bar-bluetooth-downloads"))
    }

    fn direct_provider(
        backend: Box<dyn Backend>,
    ) -> (Provider, AgentClient, AgentHost, Receiver<Inbox>) {
        direct_provider_result(Ok(backend))
    }

    fn direct_provider_result(
        backend: Result<Box<dyn Backend>, ActionError>,
    ) -> (Provider, AgentClient, AgentHost, Receiver<Inbox>) {
        let (inbox_tx, inbox_rx) = mpsc::channel();
        let (events_tx, _events_rx) = mpsc::channel();
        let (client, host) = agent_channels();
        let provider = Provider::new(
            Vec::new(),
            test_downloads(),
            backend,
            events_tx,
            client.clone(),
            inbox_tx,
        );
        (provider, client, host, inbox_rx)
    }

    fn direct_provider_with_forwarder(
        backend: Box<dyn Backend>,
    ) -> (
        Provider,
        AgentClient,
        AgentHost,
        Receiver<Inbox>,
        thread::JoinHandle<()>,
    ) {
        let (inbox_tx, inbox_rx) = mpsc::channel();
        let (events_tx, _events_rx) = mpsc::channel();
        let (client, host) = agent_channels();
        let provider = Provider::new(
            Vec::new(),
            test_downloads(),
            Ok(backend),
            events_tx,
            client.clone(),
            inbox_tx.clone(),
        );
        let forwarder = spawn_agent_forwarder(client.clone(), inbox_tx);
        (provider, client, host, inbox_rx, forwarder)
    }

    #[test]
    fn transfer_prompts_answer_the_obex_agent_and_progress_rows_follow() {
        let fake = FakeBackend::with_snapshot(snapshot());
        let (mut provider, _client, host, _rx) = direct_provider(Box::new(fake));
        provider.open(host);
        let prompt = crate::modules::bluetooth::service::obex::TransferPrompt {
            id: 7,
            transfer: "/org/bluez/obex/server/session0/transfer0".to_owned(),
            address: "11:22:33:44:55:66".to_owned(),
            filename: "photo.jpg".to_owned(),
            size: Some(100),
        };
        provider.obex.pretend_pending(prompt.clone());
        provider.handle(Inbox::Obex(ObexEvent::Prompt(prompt.clone())));
        assert_eq!(
            provider.last_published.as_ref().unwrap().transfer_prompt,
            Some(prompt.clone())
        );

        provider.handle(Inbox::Command(Command::AnswerTransfer {
            id: 7,
            accept: true,
        }));
        let data = provider.last_published.as_ref().unwrap();
        assert!(data.transfer_prompt.is_none());
        assert_eq!(data.transfers.len(), 1);
        assert_eq!(
            data.transfers[0].status,
            crate::modules::bluetooth::service::obex::TransferStatus::Queued
        );

        let progress = crate::modules::bluetooth::service::obex::Transfer {
            transfer: prompt.transfer.clone(),
            address: prompt.address.clone(),
            filename: prompt.filename.clone(),
            size: Some(100),
            transferred: 40,
            status: crate::modules::bluetooth::service::obex::TransferStatus::Active,
            destination: None,
        };
        provider.handle(Inbox::Obex(ObexEvent::Progress(progress)));
        assert_eq!(
            provider.last_published.as_ref().unwrap().transfers[0].transferred,
            40
        );

        let complete = crate::modules::bluetooth::service::obex::Transfer {
            transfer: prompt.transfer.clone(),
            address: prompt.address.clone(),
            filename: "photo (1).jpg".to_owned(),
            size: Some(100),
            transferred: 100,
            status: crate::modules::bluetooth::service::obex::TransferStatus::Complete,
            destination: Some("/home/nixunx/Downloads/photo (1).jpg".to_owned()),
        };
        provider.handle(Inbox::Obex(ObexEvent::Progress(complete)));
        let data = provider.last_published.as_ref().unwrap();
        assert_eq!(
            data.transfers[0].destination.as_deref(),
            Some("/home/nixunx/Downloads/photo (1).jpg")
        );

        let reject = crate::modules::bluetooth::service::obex::TransferPrompt {
            id: 8,
            transfer: "/org/bluez/obex/server/session0/transfer1".to_owned(),
            ..prompt
        };
        provider.obex.pretend_pending(reject.clone());
        provider.handle(Inbox::Obex(ObexEvent::Prompt(reject)));
        provider.handle(Inbox::Command(Command::AnswerTransfer {
            id: 8,
            accept: false,
        }));
        let data = provider.last_published.as_ref().unwrap();
        assert!(data.transfer_prompt.is_none());
        assert_eq!(data.transfers.len(), 1, "rejected pushes never create a row");

        provider.handle(Inbox::Command(Command::DismissTransfer(
            data.transfers[0].transfer.clone(),
        )));
        assert!(provider.last_published.as_ref().unwrap().transfers.is_empty());
    }

    #[test]
    fn open_publishes_initial_snapshot_and_only_republishes_changes() {
        let fake = FakeBackend::with_snapshot(snapshot());
        let calls = fake.handle();
        let (mut provider, _client, host, _rx) = direct_provider(Box::new(fake));
        provider.open(host);

        assert_eq!(provider.publish_count, 1);
        let data = provider.last_published.clone().unwrap();
        assert!(data.available);
        assert_eq!(data.devices.len(), 1);
        assert_eq!(data.selected_adapter.as_deref(), Some(ADAPTER));
        assert_eq!(
            calls
                .calls()
                .iter()
                .filter(|call| **call == FakeCall::Subscribe)
                .count(),
            1,
            "one coordinated subscribe+snapshot call"
        );
        assert!(calls.calls().contains(&FakeCall::RegisterAgent));

        provider.event(BackendEvent::Adapter(adapter(true)));
        assert_eq!(provider.publish_count, 1, "an equal event repaints nothing");

        let mut changed = adapter(true);
        changed.discovering = true;
        provider.event(BackendEvent::Adapter(changed));
        assert_eq!(provider.publish_count, 2);
        assert!(
            provider
                .last_published
                .as_ref()
                .unwrap()
                .adapters[0]
                .discovering
        );
    }

    #[test]
    fn commands_dispatch_backend_actions_and_update_state() {
        let mut snap = snapshot();
        snap.adapters[0].powered = false;
        let fake = FakeBackend::with_snapshot(snap);
        let calls = fake.handle();
        let (mut provider, _client, host, rx) = direct_provider(Box::new(fake));
        provider.open(host);

        provider.command(Command::SetPowered(true));
        assert!(
            provider.last_published.as_ref().unwrap().adapters[0].powered,
            "the optimistic flag is published before the worker returns"
        );
        let inbox = rx.recv_timeout(TIMEOUT).expect("action result");
        provider.handle(inbox);
        wait_until(
            || {
                calls.calls().contains(&FakeCall::SetAdapterProperty {
                    adapter: ADAPTER.to_owned(),
                    property: AdapterProperty::Powered,
                    value: true,
                })
            },
            "SetPowered call",
        );
    }

    #[test]
    fn connect_command_marks_connecting_and_clears_on_device_event() {
        let fake = FakeBackend::with_snapshot(snapshot());
        let calls = fake.handle();
        let (mut provider, _client, host, rx) = direct_provider(Box::new(fake));
        provider.open(host);

        provider.command(Command::Connect(DEVICE.to_owned()));
        assert!(provider.last_published.as_ref().unwrap().devices[0].connecting);
        let inbox = rx.recv_timeout(TIMEOUT).expect("connect result");
        provider.handle(inbox);
        wait_until(
            || {
                calls.calls().contains(&FakeCall::DeviceCall {
                    device: DEVICE.to_owned(),
                    call: DeviceCall::Connect,
                })
            },
            "Connect call",
        );

        provider.event(BackendEvent::Device(device(true, false)));
        let data = provider.last_published.as_ref().unwrap();
        assert!(data.devices[0].connected);
        assert!(!data.devices[0].connecting);
    }

    #[test]
    fn duplicate_and_late_action_results_are_ignored() {
        let fake = FakeBackend::with_snapshot(snapshot());
        let (mut provider, _client, host, _rx) = direct_provider(Box::new(fake));
        provider.open(host);

        let trust = Action::SetTrusted {
            device: DEVICE.to_owned(),
            trusted: true,
        };
        let first = provider.dispatch(trust.clone());
        let second = provider.dispatch(trust.clone());

        provider.handle(Inbox::ActionResult {
            seq: first,
            action: trust.clone(),
            result: Err(ActionError::new("old failure")),
        });
        assert!(
            provider.last_published.as_ref().unwrap().error.is_none(),
            "a late result is ignored"
        );

        provider.handle(Inbox::ActionResult {
            seq: second,
            action: trust.clone(),
            result: Err(ActionError::new("new failure")),
        });
        assert_eq!(
            provider.last_published.as_ref().unwrap().error.as_deref(),
            Some("new failure")
        );

        provider.handle(Inbox::ActionResult {
            seq: second,
            action: trust,
            result: Err(ActionError::new("duplicate failure")),
        });
        assert_eq!(
            provider.last_published.as_ref().unwrap().error.as_deref(),
            Some("new failure"),
            "a duplicate result is ignored"
        );
    }

    #[test]
    fn pair_prompt_is_published_and_answer_reaches_the_agent() {
        let fake = FakeBackend::with_snapshot(snapshot());
        let (mut provider, client, host, _rx) = direct_provider(Box::new(fake));
        let request_host = host.clone();
        provider.open(host);

        let pending = thread::spawn(move || {
            zbus::block_on(async move {
                request_host
                    .request_pin_code(zbus::zvariant::ObjectPath::try_from(DEVICE).unwrap())
                    .await
            })
        });
        let prompt = recv_prompt(&client);
        assert_eq!(prompt.device, DEVICE);
        assert_eq!(prompt.kind, AgentPromptKind::RequestPinCode);
        provider.handle(Inbox::Prompt(prompt.clone()));
        assert_eq!(
            provider.last_published.as_ref().unwrap().prompt.as_ref(),
            Some(&prompt)
        );

        provider.command(Command::AnswerPrompt {
            id: prompt.id,
            answer: PromptAnswer::Pin("1234".to_owned()),
        });
        assert_eq!(pending.join().unwrap(), Ok("1234".to_owned()));
        assert!(provider.last_published.as_ref().unwrap().prompt.is_none());

        provider.command(Command::AnswerPrompt {
            id: prompt.id,
            answer: PromptAnswer::Pin("9999".to_owned()),
        });
        assert!(provider.last_published.as_ref().unwrap().error.is_none());
    }

    fn ui_panel(state: &mut panel::State, data: PanelData) {
        state.apply(data);
    }

    #[test]
    fn ordered_forwarder_clears_canceled_prompt_and_never_publishes_a_stale_modal() {
        let fake = FakeBackend::with_snapshot(snapshot());
        let (mut provider, client, host, rx, forwarder) =
            direct_provider_with_forwarder(Box::new(fake));
        let request_host = host.clone();
        let cancel_host = host.clone();
        provider.open(host);

        let pending = thread::spawn(move || {
            zbus::block_on(async move {
                request_host
                    .request_pin_code(zbus::zvariant::ObjectPath::try_from(DEVICE).unwrap())
                    .await
            })
        });
        // Wait until the request is pending; its Prompt event is queued in the
        // ordered channel. Cancel before the provider consumes either event, so
        // both travel through the real single forwarder thread.
        wait_until(
            || !client.pending_prompts().is_empty(),
            "pending request prompt",
        );
        cancel_host.cancel_all();
        assert_eq!(pending.join().unwrap(), Err(AgentError::Canceled));

        let deadline = Instant::now() + TIMEOUT;
        let mut saw_prompt = false;
        let mut saw_canceled = false;
        while !(saw_prompt && saw_canceled) {
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(
                !remaining.is_zero(),
                "timed out waiting for ordered agent events (prompt={saw_prompt}, canceled={saw_canceled})"
            );
            let inbox = rx.recv_timeout(remaining).expect("forwarded inbox event");
            match &inbox {
                Inbox::Prompt(_) => {
                    assert!(
                        !saw_canceled,
                        "the cancellation overtook the queued prompt"
                    );
                    saw_prompt = true;
                }
                Inbox::PromptCanceled(_) => saw_canceled = true,
                _ => {}
            }
            provider.handle(inbox);
        }
        assert!(
            provider.last_published.as_ref().unwrap().prompt.is_none(),
            "cancel after prompt leaves no stale prompt published"
        );
        let mut ui = panel::State::for_display(
            crate::theme::palette::Palette::default(),
            crate::theme::settings::Borders::detached(true),
            Commands::detached(),
        );
        ui_panel(&mut ui, provider.last_published.clone().unwrap());
        assert_eq!(
            panel::active_dialog(&ui),
            panel::Dialog::None,
            "no stale modal is shown in the panel"
        );

        // Drain anything late and re-apply the snapshot: no stale modal returns.
        while let Ok(inbox) = rx.recv_timeout(Duration::from_millis(20)) {
            provider.handle(inbox);
        }
        assert!(provider.last_published.as_ref().unwrap().prompt.is_none());
        ui_panel(&mut ui, provider.last_published.clone().unwrap());
        assert_eq!(panel::active_dialog(&ui), panel::Dialog::None);
        provider.shutdown();
        drop(forwarder.join());
    }

    #[test]
    fn answer_prompt_clears_the_matching_prompt_even_when_the_agent_has_no_entry() {
        let fake = FakeBackend::with_snapshot(snapshot());
        let (mut provider, _client, host, _rx) = direct_provider(Box::new(fake));
        provider.open(host);
        let prompt = AgentPrompt {
            id: 99,
            device: DEVICE.to_owned(),
            kind: AgentPromptKind::RequestPinCode,
        };
        provider.handle(Inbox::Prompt(prompt.clone()));
        assert_eq!(
            provider.last_published.as_ref().unwrap().prompt.as_ref(),
            Some(&prompt)
        );

        provider.command(Command::AnswerPrompt {
            id: 100,
            answer: PromptAnswer::Reject,
        });
        assert_eq!(
            provider.last_published.as_ref().unwrap().prompt.as_ref(),
            Some(&prompt),
            "only the matching prompt id is cleared"
        );
        provider.command(Command::AnswerPrompt {
            id: 99,
            answer: PromptAnswer::Reject,
        });
        assert!(
            provider.last_published.as_ref().unwrap().prompt.is_none(),
            "answer clears the prompt even when agent.answer returns false"
        );
    }

    struct BlockingBackend {
        snapshot: Snapshot,
        started: Sender<()>,
        gate: Arc<(Mutex<bool>, Condvar)>,
    }

    impl Backend for BlockingBackend {
        fn subscribe(&mut self, _events: Sender<BackendEvent>) -> Result<Snapshot, ActionError> {
            Ok(self.snapshot.clone())
        }

        fn set_adapter_property(
            &mut self,
            _adapter: &AdapterId,
            _property: AdapterProperty,
            _value: bool,
        ) -> Result<(), ActionError> {
            Ok(())
        }

        fn start_discovery(&mut self, _adapter: &AdapterId) -> Result<(), ActionError> {
            Ok(())
        }

        fn stop_discovery(&mut self, _adapter: &AdapterId) -> Result<(), ActionError> {
            Ok(())
        }

        fn device_call(&mut self, _device: &DeviceId, call: DeviceCall) -> Result<(), ActionError> {
            if call == DeviceCall::Pair {
                if self.started.send(()).is_err() {
                    // The test receiver is gone; keep the backend call deterministic.
                }
                let (lock, cv) = &*self.gate;
                let mut released = lock.lock().unwrap_or_else(|p| p.into_inner());
                while !*released {
                    released = cv.wait(released).unwrap_or_else(|p| p.into_inner());
                }
            }
            Ok(())
        }

        fn set_trusted(&mut self, _device: &DeviceId, _trusted: bool) -> Result<(), ActionError> {
            Ok(())
        }

        fn remove_device(
            &mut self,
            _adapter: &AdapterId,
            _device: &DeviceId,
        ) -> Result<(), ActionError> {
            Ok(())
        }

        fn register_agent(&mut self, _agent: AgentHost) -> Result<(), ActionError> {
            Ok(())
        }

        fn unregister_agent(&mut self) -> Result<(), ActionError> {
            Ok(())
        }

        fn register_obex_agent(&mut self, _host: ObexHost) -> Result<(), ActionError> {
            Ok(())
        }

        fn unregister_obex_agent(&mut self) -> Result<(), ActionError> {
            Ok(())
        }
    }

    #[test]
    fn a_blocking_pair_call_does_not_block_prompt_answers() {
        let (started_tx, started_rx) = mpsc::channel();
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let backend = BlockingBackend {
            snapshot: snapshot(),
            started: started_tx,
            gate: gate.clone(),
        };
        let (mut provider, client, host, inbox_rx) = direct_provider(Box::new(backend));
        let request_host = host.clone();
        provider.open(host);

        provider.command(Command::Pair(DEVICE.to_owned()));
        started_rx
            .recv_timeout(TIMEOUT)
            .expect("the pair worker started");

        let pending = thread::spawn(move || {
            zbus::block_on(async move {
                request_host
                    .request_pin_code(zbus::zvariant::ObjectPath::try_from(DEVICE).unwrap())
                    .await
            })
        });
        let prompt = recv_prompt(&client);
        provider.handle(Inbox::Prompt(prompt.clone()));
        provider.command(Command::AnswerPrompt {
            id: prompt.id,
            answer: PromptAnswer::Pin("42".to_owned()),
        });
        assert_eq!(
            pending.join().unwrap(),
            Ok("42".to_owned()),
            "the provider answers while Pair is still blocked"
        );

        {
            let (lock, cv) = &*gate;
            *lock.lock().unwrap_or_else(|p| p.into_inner()) = true;
            cv.notify_all();
        }
        let inbox = inbox_rx.recv_timeout(TIMEOUT).expect("pair result");
        assert!(matches!(inbox, Inbox::ActionResult { result: Ok(()), .. }));
        provider.handle(inbox);
    }

    #[test]
    fn spawn_registers_the_agent_dispatches_commands_and_stops_cleanly() {
        let fake = FakeBackend::with_snapshot(snapshot());
        let calls = fake.handle();
        let (commands, rx) = channel();
        let handle = spawn(
            Vec::new(),
            test_downloads(),
            Box::new(move || Ok(Box::new(fake) as Box<dyn Backend>)),
            commands.clone(),
            rx,
        );

        wait_until(
            || calls.calls().contains(&FakeCall::RegisterAgent),
            "agent registration",
        );
        assert_eq!(
            calls
                .calls()
                .iter()
                .filter(|call| **call == FakeCall::Subscribe)
                .count(),
            1,
            "one coordinated subscribe+snapshot call"
        );

        commands.command(Command::SetPowered(false));
        wait_until(
            || {
                calls.calls().contains(&FakeCall::SetAdapterProperty {
                    adapter: ADAPTER.to_owned(),
                    property: AdapterProperty::Powered,
                    value: false,
                })
            },
            "SetPowered dispatch",
        );

        handle.stop();
        assert!(calls.calls().contains(&FakeCall::UnregisterAgent));
    }

    #[test]
    fn select_adapter_command_switches_the_published_device_list() {
        let mut snap = snapshot();
        let mut second = adapter(true);
        second.id = "/org/bluez/hci1".to_owned();
        second.alias = "Second".to_owned();
        snap.adapters.push(second);
        let mut other = device(false, false);
        other.id = "/org/bluez/hci1/dev_22".to_owned();
        other.adapter_id = "/org/bluez/hci1".to_owned();
        other.name = Some("Other".to_owned());
        snap.devices.push(other);
        let fake = FakeBackend::with_snapshot(snap);
        let (mut provider, _client, host, _rx) = direct_provider(Box::new(fake));
        provider.open(host);

        let before = provider.last_published.as_ref().unwrap();
        assert!(before.devices.iter().any(|device| device.name.as_deref() == Some("Headphones")));

        provider.command(Command::SelectAdapter("/org/bluez/hci1".to_owned()));
        let after = provider.last_published.as_ref().unwrap();
        assert_eq!(after.selected_adapter.as_deref(), Some("/org/bluez/hci1"));
        assert_eq!(after.devices.len(), 1);
        assert_eq!(after.devices[0].name.as_deref(), Some("Other"));
    }

    #[test]
    fn trust_and_remove_commands_dispatch_and_clear_errors_on_success() {
        let fake = FakeBackend::with_snapshot(snapshot());
        let calls = fake.handle();
        let (mut provider, _client, host, rx) = direct_provider(Box::new(fake));
        provider.open(host);

        calls.set_action_error("trust denied");
        provider.command(Command::SetTrusted {
            device: DEVICE.to_owned(),
            trusted: true,
        });
        assert!(
            provider.last_published.as_ref().unwrap().devices[0].trusted,
            "trust flips optimistically before the worker returns"
        );
        let inbox = rx.recv_timeout(TIMEOUT).expect("trust failure");
        provider.handle(inbox);
        assert_eq!(
            provider.last_published.as_ref().unwrap().error.as_deref(),
            Some("trust denied")
        );
        assert!(
            !provider.last_published.as_ref().unwrap().devices[0].trusted,
            "a failed trust reverts the flag"
        );
        wait_until(
            || {
                calls.calls().contains(&FakeCall::SetTrusted {
                    device: DEVICE.to_owned(),
                    trusted: true,
                })
            },
            "SetTrusted call",
        );

        provider.command(Command::DismissError);
        assert!(provider.last_published.as_ref().unwrap().error.is_none());

        calls.clear_action_failure();
        provider.command(Command::SetTrusted {
            device: DEVICE.to_owned(),
            trusted: true,
        });
        let inbox = rx.recv_timeout(TIMEOUT).expect("trust success");
        provider.handle(inbox);
        assert!(provider.last_published.as_ref().unwrap().error.is_none());

        calls.set_action_error("remove failed");
        provider.command(Command::RemoveDevice(DEVICE.to_owned()));
        let inbox = rx.recv_timeout(TIMEOUT).expect("remove failure");
        provider.handle(inbox);
        assert_eq!(
            provider.last_published.as_ref().unwrap().error.as_deref(),
            Some("remove failed")
        );
        wait_until(
            || {
                calls.calls().contains(&FakeCall::RemoveDevice {
                    adapter: ADAPTER.to_owned(),
                    device: DEVICE.to_owned(),
                })
            },
            "RemoveDevice call",
        );

        calls.clear_action_failure();
        provider.command(Command::RemoveDevice(DEVICE.to_owned()));
        let inbox = rx.recv_timeout(TIMEOUT).expect("remove success");
        provider.handle(inbox);
        assert!(
            provider.last_published.as_ref().unwrap().error.is_none(),
            "the next successful action clears the error"
        );
    }

    #[test]
    fn backend_open_failure_publishes_unavailable_error() {
        let (mut provider, _client, host, _rx) =
            direct_provider_result(Err(ActionError::new("system bus unavailable")));
        provider.open(host);
        let data = provider.last_published.clone().expect("published state");
        assert!(!data.available);
        assert_eq!(data.error.as_deref(), Some("system bus unavailable"));
        assert!(data.adapters.is_empty());
        assert!(data.devices.is_empty());
        assert_eq!(provider.publish_count, 1);
        provider.command(Command::DismissError);
        assert!(provider.last_published.as_ref().unwrap().error.is_none());
        provider.shutdown();
    }

    #[test]
    fn spawn_opens_the_backend_on_its_thread_and_stops_after_failure() {
        let (opened_tx, opened_rx) = mpsc::channel();
        let (commands, rx) = channel();
        let caller = thread::current().id();
        let handle = spawn(
            Vec::new(),
            test_downloads(),
            Box::new(move || {
                let _sent = opened_tx.send(thread::current().id() != caller);
                Err(ActionError::new(
                    "org.freedesktop.DBus.Error.ServiceUnknown",
                ))
            }),
            commands,
            rx,
        );
        assert!(
            opened_rx.recv_timeout(TIMEOUT).expect("factory ran"),
            "the backend factory runs on the provider thread, not the UI thread"
        );
        handle.stop();
    }

    #[test]
    fn disconnect_and_untrust_commands_dispatch_to_the_backend() {
        let mut snap = snapshot();
        snap.devices[0].connected = true;
        snap.devices[0].paired = true;
        snap.devices[0].trusted = true;
        let fake = FakeBackend::with_snapshot(snap);
        let calls = fake.handle();
        let (mut provider, _client, host, _rx) = direct_provider(Box::new(fake));
        provider.open(host);

        provider.command(Command::Disconnect(DEVICE.to_owned()));
        wait_until(
            || {
                calls.calls().contains(&FakeCall::DeviceCall {
                    device: DEVICE.to_owned(),
                    call: DeviceCall::Disconnect,
                })
            },
            "Disconnect call",
        );
        provider.command(Command::SetTrusted {
            device: DEVICE.to_owned(),
            trusted: false,
        });
        wait_until(
            || {
                calls.calls().contains(&FakeCall::SetTrusted {
                    device: DEVICE.to_owned(),
                    trusted: false,
                })
            },
            "Untrust call",
        );
    }

    #[test]
    fn subscribe_failure_publishes_unavailable_error() {
        let mut fake = FakeBackend::with_snapshot(snapshot());
        fake.fail_subscribe("no match rule");
        let (mut provider, _client, host, _rx) = direct_provider(Box::new(fake));
        provider.open(host);
        let data = provider.last_published.clone().expect("published state");
        assert!(!data.available);
        assert_eq!(data.error.as_deref(), Some("no match rule"));
        assert!(data.devices.is_empty());
    }
}
