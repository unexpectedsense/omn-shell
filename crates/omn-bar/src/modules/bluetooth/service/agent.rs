//! The BlueZ `org.bluez.Agent1` pairing agent and its prompt channels.
//!
//! `AgentHost` is served over D-Bus on its own connection. Pairing requests push
//! an `AgentPrompt` to the provider through `AgentClient` and await a matching
//! `PromptAnswer` asynchronously, so the provider and UI threads never block on
//! BlueZ. Display prompts update in place and return immediately; `Cancel` and
//! `Release` drop pending waits and clear queued prompts.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use zbus::zvariant::ObjectPath;

use crate::modules::bluetooth::service::model::DeviceId;

pub(crate) const AGENT_PATH: &str = "/org/omynix/omnbar/agent";
pub(crate) const AGENT_CAPABILITY: &str = "KeyboardDisplay";
pub(crate) const AGENT_MANAGER_PATH: &str = "/org/bluez";
pub(crate) const AGENT_MANAGER_IFACE: &str = "org.bluez.AgentManager1";

/// A prompt sent from the BlueZ agent to the provider.
#[derive(Clone, Debug, PartialEq)]
pub struct AgentPrompt {
    pub id: u64,
    pub device: DeviceId,
    pub kind: AgentPromptKind,
}

/// The kind of pairing question or display update.
#[derive(Clone, Debug, PartialEq)]
pub enum AgentPromptKind {
    RequestPinCode,
    DisplayPinCode(String),
    RequestPasskey,
    DisplayPasskey { passkey: u32, entered: u16 },
    ConfirmPasskey(u32),
    AuthorizePairing,
    AuthorizeService { uuid: String, name: String },
}

/// The answer sent by the provider for one prompt.
#[derive(Clone, Debug, PartialEq)]
pub enum PromptAnswer {
    Pin(String),
    Passkey(u32),
    Accept,
    Reject,
    Acknowledge,
}

/// One ordered event on the agent -> provider channel: a new/updated prompt or
/// the ids BlueZ `Cancel`/`Release` cleared, in arrival order.
#[derive(Clone, Debug, PartialEq)]
pub enum AgentEvent {
    Prompt(AgentPrompt),
    Canceled(Vec<u64>),
}

/// D-Bus errors returned to BlueZ by `Agent1`.
#[derive(Debug, PartialEq, Eq, zbus::DBusError)]
#[zbus(prefix = "org.bluez.Error")]
pub enum AgentError {
    Canceled,
    Rejected,
    InvalidArguments,
}

enum PendingEntry {
    Request {
        sender: async_channel::Sender<PromptAnswer>,
        #[cfg(test)]
        prompt: AgentPrompt,
    },
    Display {
        prompt: AgentPrompt,
    },
}

impl PendingEntry {
    #[cfg(test)]
    fn prompt(&self) -> &AgentPrompt {
        match self {
            Self::Request { prompt, .. } | Self::Display { prompt } => prompt,
        }
    }
}

struct Inner {
    next_id: AtomicU64,
    pending: Mutex<HashMap<u64, PendingEntry>>,
    events_tx: async_channel::Sender<AgentEvent>,
    events_rx: async_channel::Receiver<AgentEvent>,
}

fn lock_pending(inner: &Inner) -> MutexGuard<'_, HashMap<u64, PendingEntry>> {
    inner
        .pending
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
}

impl Inner {
    /// Drops every pending wait (waking it with `Err(Canceled)`) and queues one
    /// `Canceled(ids)` event on the same ordered channel as prompts, while
    /// holding the pending lock so any prompt sent before this cancellation is
    /// already ahead of it and any new request gets a new id after it.
    fn cancel_all(&self) {
        let removed = {
            let mut pending = lock_pending(self);
            let removed = std::mem::take(&mut *pending);
            let mut ids: Vec<u64> = removed.keys().copied().collect();
            ids.sort_unstable();
            if !ids.is_empty() {
                let _ = self.events_tx.try_send(AgentEvent::Canceled(ids));
            }
            removed
        };
        drop(removed);
    }
}

/// The provider-side end of the agent prompt protocol.
#[derive(Clone)]
pub struct AgentClient {
    inner: Arc<Inner>,
}

impl AgentClient {
    /// Receives the next ordered agent event without waiting.
    #[cfg(test)]
    pub fn try_recv(&self) -> Result<AgentEvent, async_channel::TryRecvError> {
        self.inner.events_rx.try_recv()
    }

    /// Receives the next ordered agent event from a blocking thread.
    pub fn recv_blocking(&self) -> Result<AgentEvent, async_channel::RecvError> {
        self.inner.events_rx.recv_blocking()
    }

    /// Sends the answer for one prompt. Returns false when the prompt is no
    /// longer pending (already answered, canceled or released).
    pub fn answer(&self, id: u64, answer: PromptAnswer) -> bool {
        let entry = {
            let mut pending = lock_pending(&self.inner);
            let remove = match pending.get(&id) {
                Some(PendingEntry::Request { .. }) => true,
                Some(PendingEntry::Display { .. }) => {
                    matches!(&answer, PromptAnswer::Acknowledge | PromptAnswer::Reject)
                }
                None => false,
            };
            if !remove {
                return false;
            }
            pending.remove(&id)
        };
        match entry {
            Some(PendingEntry::Request { sender, .. }) => sender.try_send(answer).is_ok(),
            Some(PendingEntry::Display { .. }) => true,
            None => false,
        }
    }

    /// Cancels pending waits and closes the ordered event queue, waking the
    /// blocking receiver. Used when the provider stops. The event receiver
    /// closes before pending waits are canceled so no late prompt can arrive
    /// after shutdown began.
    pub fn close(&self) {
        self.inner.events_rx.close();
        self.inner.cancel_all();
    }

    /// The prompts currently awaiting an answer or acknowledgement, ordered by id.
    #[cfg(test)]
    pub fn pending_prompts(&self) -> Vec<AgentPrompt> {
        let pending = lock_pending(&self.inner);
        let mut prompts: Vec<AgentPrompt> = pending
            .values()
            .map(|entry| entry.prompt().clone())
            .collect();
        prompts.sort_by_key(|prompt| prompt.id);
        prompts
    }
}

/// The BlueZ `org.bluez.Agent1` object. Checked into the backend to be served
/// on the agent connection.
#[derive(Clone)]
pub struct AgentHost {
    inner: Arc<Inner>,
}

/// Creates the linked provider client and BlueZ agent host.
pub fn agent_channels() -> (AgentClient, AgentHost) {
    let (events_tx, events_rx) = async_channel::unbounded();
    let inner = Arc::new(Inner {
        next_id: AtomicU64::new(1),
        pending: Mutex::new(HashMap::new()),
        events_tx,
        events_rx,
    });
    (
        AgentClient {
            inner: inner.clone(),
        },
        AgentHost { inner },
    )
}

impl AgentHost {
    /// Cancels pending waits and clears prompts without a D-Bus call, used when
    /// the agent is unregistered.
    pub(crate) fn cancel_all(&self) {
        self.inner.cancel_all();
    }

    async fn request(
        &self,
        device: DeviceId,
        kind: AgentPromptKind,
    ) -> Result<PromptAnswer, AgentError> {
        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let prompt = AgentPrompt { id, device, kind };
        let (sender, receiver) = async_channel::bounded(1);
        {
            let mut pending = lock_pending(&self.inner);
            pending.insert(
                id,
                PendingEntry::Request {
                    sender,
                    #[cfg(test)]
                    prompt: prompt.clone(),
                },
            );
            if self
                .inner
                .events_tx
                .try_send(AgentEvent::Prompt(prompt))
                .is_err()
            {
                pending.remove(&id);
                return Err(AgentError::Canceled);
            }
        }
        match receiver.recv().await {
            Ok(answer) => Ok(answer),
            Err(_) => Err(AgentError::Canceled),
        }
    }

    fn push_display(&self, device: DeviceId, kind: AgentPromptKind) {
        let mut pending = lock_pending(&self.inner);
        let existing = pending.iter().find_map(|(id, entry)| match entry {
            PendingEntry::Display { prompt } if prompt.device == device => Some(*id),
            _ => None,
        });
        let id = existing.unwrap_or_else(|| self.inner.next_id.fetch_add(1, Ordering::Relaxed));
        let prompt = AgentPrompt { id, device, kind };
        pending.insert(
            id,
            PendingEntry::Display {
                prompt: prompt.clone(),
            },
        );
        if self
            .inner
            .events_tx
            .try_send(AgentEvent::Prompt(prompt))
            .is_err()
        {
            pending.remove(&id);
        }
    }
}

fn accept_answer(answer: PromptAnswer) -> Result<(), AgentError> {
    match answer {
        PromptAnswer::Accept => Ok(()),
        PromptAnswer::Reject => Err(AgentError::Rejected),
        _ => Err(AgentError::InvalidArguments),
    }
}

/// Maps standard Bluetooth SIG service UUIDs to a display name, falling back
/// to the UUID itself for unknown services.
fn service_name(uuid: &str) -> String {
    let normalized = uuid.trim().to_ascii_lowercase();
    let known = normalized
        .strip_prefix("0000")
        .and_then(|rest| rest.strip_suffix("-0000-1000-8000-00805f9b34fb"))
        .and_then(|short| u16::from_str_radix(short, 16).ok())
        .and_then(|id| match id {
            0x1101 => Some("Serial Port"),
            0x1102 => Some("LAN Access"),
            0x1103 => Some("Dial-up Networking"),
            0x1104 => Some("IrMC Sync"),
            0x1105 => Some("OBEX Object Push"),
            0x1106 => Some("OBEX File Transfer"),
            0x1107 => Some("IrMC Sync Command"),
            0x1108 => Some("Headset"),
            0x1109 => Some("Cordless Telephony"),
            0x110a => Some("Audio Source"),
            0x110b => Some("Audio Sink"),
            0x110c => Some("A/V Remote Control Target"),
            0x110d => Some("Advanced Audio Distribution"),
            0x110e => Some("A/V Remote Control"),
            0x110f => Some("Video Conferencing"),
            0x1110 => Some("Intercom"),
            0x1111 => Some("Fax"),
            0x1112 => Some("Headset Audio Gateway"),
            0x1113 => Some("WAP"),
            0x1114 => Some("WAP Client"),
            0x1115 => Some("PANU"),
            0x1116 => Some("NAP"),
            0x1117 => Some("GN"),
            0x1118 => Some("Direct Printing"),
            0x1119 => Some("Reference Printing"),
            0x111a => Some("Imaging"),
            0x111b => Some("Imaging Responder"),
            0x111c => Some("Imaging Automatic Archive"),
            0x111d => Some("Imaging Referenced Objects"),
            0x111e => Some("Handsfree"),
            0x111f => Some("Handsfree Audio Gateway"),
            0x1120 => Some("Direct Printing Reference Objects"),
            0x1121 => Some("Reflected UI"),
            0x1122 => Some("Basic Printing"),
            0x1123 => Some("Printing Status"),
            0x1124 => Some("Human Interface Device"),
            0x1125 => Some("Hardcopy Cable Replacement"),
            0x1126 => Some("HCR Print"),
            0x1127 => Some("HCR Scan"),
            0x1128 => Some("Common ISDN Access"),
            0x112d => Some("SIM Access"),
            0x112e => Some("Phonebook Access Client"),
            0x112f => Some("Phonebook Access Server"),
            0x1130 => Some("Phonebook Access"),
            0x1131 => Some("Headset HS"),
            0x1132 => Some("Message Access Server"),
            0x1133 => Some("Message Notification Server"),
            0x1134 => Some("Message Access Profile"),
            0x1135 => Some("GNSS"),
            0x1200 => Some("PnP Information"),
            0x1201 => Some("Generic Networking"),
            0x1202 => Some("Generic File Transfer"),
            0x1203 => Some("Generic Audio"),
            0x1204 => Some("Generic Telephony"),
            0x1205 => Some("UPnP"),
            0x1206 => Some("UPnP IP Transport"),
            _ => None,
        });
    known
        .map(str::to_owned)
        .unwrap_or_else(|| uuid.trim().to_owned())
}

#[zbus::interface(name = "org.bluez.Agent1")]
impl AgentHost {
    #[zbus(name = "RequestPinCode")]
    pub(crate) async fn request_pin_code(
        &self,
        device: ObjectPath<'_>,
    ) -> Result<String, AgentError> {
        match self
            .request(device.as_str().to_owned(), AgentPromptKind::RequestPinCode)
            .await?
        {
            PromptAnswer::Pin(pin) => Ok(pin),
            PromptAnswer::Reject => Err(AgentError::Rejected),
            _ => Err(AgentError::InvalidArguments),
        }
    }

    #[zbus(name = "DisplayPinCode")]
    async fn display_pin_code(&self, device: ObjectPath<'_>, pincode: String) {
        self.push_display(
            device.as_str().to_owned(),
            AgentPromptKind::DisplayPinCode(pincode),
        );
    }

    #[zbus(name = "RequestPasskey")]
    async fn request_passkey(&self, device: ObjectPath<'_>) -> Result<u32, AgentError> {
        match self
            .request(device.as_str().to_owned(), AgentPromptKind::RequestPasskey)
            .await?
        {
            PromptAnswer::Passkey(passkey) => Ok(passkey),
            PromptAnswer::Reject => Err(AgentError::Rejected),
            _ => Err(AgentError::InvalidArguments),
        }
    }

    #[zbus(name = "DisplayPasskey")]
    async fn display_passkey(&self, device: ObjectPath<'_>, passkey: u32, entered: u16) {
        self.push_display(
            device.as_str().to_owned(),
            AgentPromptKind::DisplayPasskey { passkey, entered },
        );
    }

    #[zbus(name = "RequestConfirmation")]
    async fn request_confirmation(
        &self,
        device: ObjectPath<'_>,
        passkey: u32,
    ) -> Result<(), AgentError> {
        let answer = self
            .request(
                device.as_str().to_owned(),
                AgentPromptKind::ConfirmPasskey(passkey),
            )
            .await?;
        accept_answer(answer)
    }

    #[zbus(name = "RequestAuthorization")]
    async fn request_authorization(&self, device: ObjectPath<'_>) -> Result<(), AgentError> {
        let answer = self
            .request(
                device.as_str().to_owned(),
                AgentPromptKind::AuthorizePairing,
            )
            .await?;
        accept_answer(answer)
    }

    #[zbus(name = "AuthorizeService")]
    async fn authorize_service(
        &self,
        device: ObjectPath<'_>,
        uuid: String,
    ) -> Result<(), AgentError> {
        let name = service_name(&uuid);
        let answer = self
            .request(
                device.as_str().to_owned(),
                AgentPromptKind::AuthorizeService { uuid, name },
            )
            .await?;
        accept_answer(answer)
    }

    #[zbus(name = "Cancel")]
    async fn cancel(&self) {
        self.inner.cancel_all();
    }

    #[zbus(name = "Release")]
    async fn release(&self) {
        self.inner.cancel_all();
    }
}

#[cfg(test)]
mod tests {
    // Bounded test waits use a wall-clock deadline instead of the Rune clock.
    #![allow(clippy::disallowed_methods)]

    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use async_channel::TryRecvError;
    use zbus::DBusError;
    use zbus::zvariant::ObjectPath;

    use super::*;
    use crate::modules::bluetooth::service::backend::Backend;
    use crate::modules::bluetooth::service::fake::{FakeBackend, FakeCall};

    const DEVICE: &str = "/org/bluez/hci0/dev_11_22_33_44_55_66";
    const TIMEOUT: Duration = Duration::from_secs(2);

    fn spawn_call<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> mpsc::Receiver<T> {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _sent = tx.send(f());
        });
        rx
    }

    fn wait<T>(rx: &mpsc::Receiver<T>) -> T {
        rx.recv_timeout(TIMEOUT).expect("operation timed out")
    }

    fn recv_prompt(client: &AgentClient) -> AgentPrompt {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            match client.try_recv() {
                Ok(AgentEvent::Prompt(prompt)) => return prompt,
                Ok(AgentEvent::Canceled(_)) => {}
                Err(TryRecvError::Empty) => {
                    assert!(
                        Instant::now() < deadline,
                        "timed out waiting for agent prompt"
                    );
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(TryRecvError::Closed) => panic!("agent prompt channel closed"),
            }
        }
    }

    /// Drains the ordered agent event channel through one `Canceled` event,
    /// returning the prompts seen before it and its canceled ids.
    fn events_until_canceled(client: &AgentClient) -> (Vec<AgentPrompt>, Vec<u64>) {
        let deadline = Instant::now() + TIMEOUT;
        let mut prompts = Vec::new();
        loop {
            match client.try_recv() {
                Ok(AgentEvent::Prompt(prompt)) => prompts.push(prompt),
                Ok(AgentEvent::Canceled(ids)) => return (prompts, ids),
                Err(TryRecvError::Empty) => {
                    assert!(
                        Instant::now() < deadline,
                        "timed out waiting for canceled event"
                    );
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(TryRecvError::Closed) => panic!("agent event channel closed"),
            }
        }
    }

    fn wait_pending_prompts(client: &AgentClient, expected: usize) -> Vec<AgentPrompt> {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let prompts = client.pending_prompts();
            if prompts.len() == expected {
                return prompts;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {expected} pending prompts, saw {}",
                prompts.len()
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn start_request_pin(host: &AgentHost) -> mpsc::Receiver<Result<String, AgentError>> {
        let host = host.clone();
        spawn_call(move || {
            zbus::block_on(async move {
                host.request_pin_code(ObjectPath::try_from(DEVICE).unwrap())
                    .await
            })
        })
    }

    fn start_request_passkey(host: &AgentHost) -> mpsc::Receiver<Result<u32, AgentError>> {
        let host = host.clone();
        spawn_call(move || {
            zbus::block_on(async move {
                host.request_passkey(ObjectPath::try_from(DEVICE).unwrap())
                    .await
            })
        })
    }

    fn start_request_confirmation(
        host: &AgentHost,
        passkey: u32,
    ) -> mpsc::Receiver<Result<(), AgentError>> {
        let host = host.clone();
        spawn_call(move || {
            zbus::block_on(async move {
                host.request_confirmation(ObjectPath::try_from(DEVICE).unwrap(), passkey)
                    .await
            })
        })
    }

    fn start_request_authorization(host: &AgentHost) -> mpsc::Receiver<Result<(), AgentError>> {
        let host = host.clone();
        spawn_call(move || {
            zbus::block_on(async move {
                host.request_authorization(ObjectPath::try_from(DEVICE).unwrap())
                    .await
            })
        })
    }

    fn start_authorize_service(
        host: &AgentHost,
        uuid: &str,
    ) -> mpsc::Receiver<Result<(), AgentError>> {
        let host = host.clone();
        let uuid = uuid.to_owned();
        spawn_call(move || {
            zbus::block_on(async move {
                host.authorize_service(ObjectPath::try_from(DEVICE).unwrap(), uuid)
                    .await
            })
        })
    }

    fn display_pin(host: &AgentHost, pincode: &str) -> mpsc::Receiver<()> {
        let host = host.clone();
        let pincode = pincode.to_owned();
        spawn_call(move || {
            zbus::block_on(async move {
                host.display_pin_code(ObjectPath::try_from(DEVICE).unwrap(), pincode)
                    .await
            })
        })
    }

    fn display_passkey(host: &AgentHost, passkey: u32, entered: u16) -> mpsc::Receiver<()> {
        let host = host.clone();
        spawn_call(move || {
            zbus::block_on(async move {
                host.display_passkey(ObjectPath::try_from(DEVICE).unwrap(), passkey, entered)
                    .await
            })
        })
    }

    #[test]
    fn request_pin_code_routes_prompt_and_returns_answer() {
        let (client, host) = agent_channels();
        let pending = start_request_pin(&host);
        let prompt = recv_prompt(&client);
        assert_eq!(prompt.device, DEVICE);
        assert_eq!(prompt.kind, AgentPromptKind::RequestPinCode);
        assert!(prompt.id > 0);
        assert!(client.answer(prompt.id, PromptAnswer::Pin("1234".to_owned())));
        assert_eq!(wait(&pending), Ok("1234".to_owned()));
        assert!(client.pending_prompts().is_empty());
    }

    #[test]
    fn reject_answer_maps_to_rejected_error() {
        let (client, host) = agent_channels();
        let pending = start_request_pin(&host);
        let prompt = recv_prompt(&client);
        assert!(client.answer(prompt.id, PromptAnswer::Reject));
        assert_eq!(wait(&pending), Err(AgentError::Rejected));
        assert!(!client.answer(prompt.id, PromptAnswer::Pin("0000".to_owned())));
    }

    #[test]
    fn request_passkey_returns_numeric_value() {
        let (client, host) = agent_channels();
        let pending = start_request_passkey(&host);
        let prompt = recv_prompt(&client);
        assert_eq!(prompt.device, DEVICE);
        assert_eq!(prompt.kind, AgentPromptKind::RequestPasskey);
        assert!(client.answer(prompt.id, PromptAnswer::Passkey(123456)));
        assert_eq!(wait(&pending), Ok(123456));
    }

    #[test]
    fn request_confirmation_accepts_and_rejects() {
        let (client, host) = agent_channels();
        let pending = start_request_confirmation(&host, 654321);
        let prompt = recv_prompt(&client);
        assert_eq!(prompt.device, DEVICE);
        assert_eq!(prompt.kind, AgentPromptKind::ConfirmPasskey(654321));
        assert!(client.answer(prompt.id, PromptAnswer::Accept));
        assert_eq!(wait(&pending), Ok(()));

        let pending = start_request_confirmation(&host, 111111);
        let prompt = recv_prompt(&client);
        assert_eq!(prompt.kind, AgentPromptKind::ConfirmPasskey(111111));
        assert!(client.answer(prompt.id, PromptAnswer::Reject));
        assert_eq!(wait(&pending), Err(AgentError::Rejected));
    }

    #[test]
    fn request_authorization_accepts_and_rejects() {
        let (client, host) = agent_channels();
        let pending = start_request_authorization(&host);
        let prompt = recv_prompt(&client);
        assert_eq!(prompt.device, DEVICE);
        assert_eq!(prompt.kind, AgentPromptKind::AuthorizePairing);
        assert!(client.answer(prompt.id, PromptAnswer::Accept));
        assert_eq!(wait(&pending), Ok(()));

        let pending = start_request_authorization(&host);
        let prompt = recv_prompt(&client);
        assert_eq!(prompt.kind, AgentPromptKind::AuthorizePairing);
        assert!(client.answer(prompt.id, PromptAnswer::Reject));
        assert_eq!(wait(&pending), Err(AgentError::Rejected));
    }

    #[test]
    fn authorize_service_carries_uuid_and_name() {
        let uuid = "0000110b-0000-1000-8000-00805f9b34fb";
        let (client, host) = agent_channels();
        let pending = start_authorize_service(&host, uuid);
        let prompt = recv_prompt(&client);
        assert_eq!(prompt.device, DEVICE);
        assert_eq!(
            prompt.kind,
            AgentPromptKind::AuthorizeService {
                uuid: uuid.to_owned(),
                name: "Audio Sink".to_owned(),
            }
        );
        assert!(client.answer(prompt.id, PromptAnswer::Accept));
        assert_eq!(wait(&pending), Ok(()));
    }

    #[test]
    fn authorize_service_unknown_uuid_uses_uuid_as_name() {
        let uuid = "12345678-1234-5678-1234-56789abcdef0";
        let (client, host) = agent_channels();
        let pending = start_authorize_service(&host, uuid);
        let prompt = recv_prompt(&client);
        assert_eq!(
            prompt.kind,
            AgentPromptKind::AuthorizeService {
                uuid: uuid.to_owned(),
                name: uuid.to_owned(),
            }
        );
        assert!(client.answer(prompt.id, PromptAnswer::Reject));
        assert_eq!(wait(&pending), Err(AgentError::Rejected));
    }

    #[test]
    fn mismatched_answer_is_invalid_arguments() {
        let (client, host) = agent_channels();
        let pending = start_request_pin(&host);
        let prompt = recv_prompt(&client);
        assert!(client.answer(prompt.id, PromptAnswer::Passkey(1234)));
        assert_eq!(wait(&pending), Err(AgentError::InvalidArguments));
    }

    #[test]
    fn display_pin_code_pushes_prompt_and_acknowledge_clears() {
        let (client, host) = agent_channels();
        wait(&display_pin(&host, "0420"));
        let prompt = recv_prompt(&client);
        assert_eq!(prompt.device, DEVICE);
        assert_eq!(
            prompt.kind,
            AgentPromptKind::DisplayPinCode("0420".to_owned())
        );
        assert_eq!(client.pending_prompts(), vec![prompt.clone()]);
        assert!(!client.answer(prompt.id, PromptAnswer::Pin("1".to_owned())));
        assert!(client.answer(prompt.id, PromptAnswer::Acknowledge));
        assert!(client.pending_prompts().is_empty());
    }

    #[test]
    fn display_passkey_updates_entered_and_returns_immediately() {
        let (client, host) = agent_channels();
        wait(&display_passkey(&host, 123456, 0));
        let first = recv_prompt(&client);
        assert_eq!(
            first.kind,
            AgentPromptKind::DisplayPasskey {
                passkey: 123456,
                entered: 0,
            }
        );

        wait(&display_passkey(&host, 123456, 3));
        let second = recv_prompt(&client);
        assert_eq!(second.id, first.id, "the same display prompt is updated");
        assert_eq!(
            second.kind,
            AgentPromptKind::DisplayPasskey {
                passkey: 123456,
                entered: 3,
            }
        );
        assert_eq!(client.pending_prompts(), vec![second.clone()]);
        assert!(client.answer(second.id, PromptAnswer::Acknowledge));
        assert!(client.pending_prompts().is_empty());
    }

    #[test]
    fn cancel_cancels_pending_request_and_clears_prompts() {
        let (client, host) = agent_channels();
        wait(&display_pin(&host, "0000"));
        let pending = start_request_pin(&host);
        let prompts = wait_pending_prompts(&client, 2);
        let request_prompt = prompts
            .iter()
            .find(|prompt| prompt.kind == AgentPromptKind::RequestPinCode)
            .cloned()
            .expect("request prompt is pending");
        let display_prompt = prompts
            .iter()
            .find(|prompt| matches!(prompt.kind, AgentPromptKind::DisplayPinCode(_)))
            .cloned()
            .expect("display prompt is pending");

        let mut expected: Vec<u64> = prompts.iter().map(|prompt| prompt.id).collect();
        expected.sort_unstable();
        wait(&spawn_call({
            let host = host.clone();
            move || zbus::block_on(async move { host.cancel().await })
        }));
        assert_eq!(wait(&pending), Err(AgentError::Canceled));
        assert!(client.pending_prompts().is_empty());
        assert!(!client.answer(request_prompt.id, PromptAnswer::Pin("9999".to_owned())));
        assert!(!client.answer(display_prompt.id, PromptAnswer::Acknowledge));
        let (seen, canceled) = events_until_canceled(&client);
        let mut seen_ids: Vec<u64> = seen.iter().map(|prompt| prompt.id).collect();
        seen_ids.sort_unstable();
        assert_eq!(
            seen_ids, expected,
            "queued prompts arrive before the cancellation event"
        );
        assert_eq!(canceled, expected);
        assert_eq!(client.try_recv().unwrap_err(), TryRecvError::Empty);
    }

    #[test]
    fn release_cancels_pending_request_and_clears_prompts() {
        let (client, host) = agent_channels();
        let pending = start_request_passkey(&host);
        let prompts = wait_pending_prompts(&client, 1);
        assert_eq!(prompts[0].kind, AgentPromptKind::RequestPasskey);
        let expected: Vec<u64> = prompts.iter().map(|prompt| prompt.id).collect();
        wait(&spawn_call({
            let host = host.clone();
            move || zbus::block_on(async move { host.release().await })
        }));
        assert_eq!(wait(&pending), Err(AgentError::Canceled));
        assert!(client.pending_prompts().is_empty());
        let (seen, canceled) = events_until_canceled(&client);
        assert_eq!(seen.len(), 1, "the release follows the queued prompt");
        assert_eq!(seen[0].id, expected[0]);
        assert_eq!(canceled, expected);
        assert_eq!(client.try_recv().unwrap_err(), TryRecvError::Empty);
    }

    #[test]
    fn cancel_and_release_events_follow_requests_and_displays_in_order() {
        let (client, host) = agent_channels();
        wait(&display_pin(&host, "0000"));
        let pending = start_request_pin(&host);
        let prompts = wait_pending_prompts(&client, 2);
        let mut expected: Vec<u64> = prompts.iter().map(|prompt| prompt.id).collect();
        expected.sort_unstable();
        wait(&spawn_call({
            let host = host.clone();
            move || zbus::block_on(async move { host.cancel().await })
        }));
        assert_eq!(wait(&pending), Err(AgentError::Canceled));
        let (seen, canceled) = events_until_canceled(&client);
        assert_eq!(seen.len(), 2, "both queued prompts precede the cancellation");
        assert_eq!(canceled, expected);

        wait(&display_passkey(&host, 123456, 0));
        let pending = start_request_passkey(&host);
        let prompts = wait_pending_prompts(&client, 2);
        let mut expected: Vec<u64> = prompts.iter().map(|prompt| prompt.id).collect();
        expected.sort_unstable();
        wait(&spawn_call({
            let host = host.clone();
            move || zbus::block_on(async move { host.release().await })
        }));
        assert_eq!(wait(&pending), Err(AgentError::Canceled));
        let (seen, canceled) = events_until_canceled(&client);
        assert_eq!(seen.len(), 2, "both queued prompts precede the release");
        let mut seen_ids: Vec<u64> = seen.iter().map(|prompt| prompt.id).collect();
        seen_ids.sort_unstable();
        assert_eq!(seen_ids, expected);
        assert_eq!(canceled, expected);
    }

    #[test]
    fn close_closes_event_receiver_before_canceling_and_wakes_waiters() {
        let (client, host) = agent_channels();
        let pending = start_request_passkey(&host);
        let prompt = recv_prompt(&client);
        assert_eq!(prompt.kind, AgentPromptKind::RequestPasskey);
        let waiter_client = client.clone();
        let waiter = spawn_call(move || {
            waiter_client
                .recv_blocking()
                .map(|_| ())
                .map_err(|_| ())
        });
        client.close();
        assert!(wait(&waiter).is_err(), "blocked event receiver wakes up");
        assert_eq!(wait(&pending), Err(AgentError::Canceled));
        assert_eq!(
            client.try_recv().unwrap_err(),
            TryRecvError::Closed,
            "the event channel closes before pending waits cancel"
        );
    }

    #[test]
    fn dbus_error_names_match_bluez() {
        assert_eq!(
            AgentError::Canceled.name().as_str(),
            "org.bluez.Error.Canceled"
        );
        assert_eq!(
            AgentError::Rejected.name().as_str(),
            "org.bluez.Error.Rejected"
        );
    }

    #[test]
    fn fake_backend_records_agent_registration_calls() {
        let mut fake = FakeBackend::new();
        let (_client, host) = agent_channels();
        fake.register_agent(host).unwrap();
        fake.unregister_agent().unwrap();

        fake.fail_actions("org.bluez.Error.Failed: no agent manager");
        let (_client2, second_host) = agent_channels();
        assert!(fake.register_agent(second_host).is_err());
        assert!(fake.unregister_agent().is_err());

        fake.clear_action_failure();
        fake.unregister_agent().unwrap();
        assert_eq!(
            fake.calls(),
            vec![
                FakeCall::RegisterAgent,
                FakeCall::UnregisterAgent,
                FakeCall::RegisterAgent,
                FakeCall::UnregisterAgent,
                FakeCall::UnregisterAgent,
            ]
        );
    }
}
