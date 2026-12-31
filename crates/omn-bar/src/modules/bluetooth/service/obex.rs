//! Incoming OBEX Object Push transfers (`org.bluez.obex.Agent1`).
//!
//! `ObexHost` is served on the session bus and registered with
//! `org.bluez.obex.AgentManager1`; registering activates `obexd`, which then
//! advertises OPP on the adapter. Every push asks the provider for an answer
//! (`AuthorizePush`) and, once accepted, watches the Transfer1 properties for
//! progress until completion or error. Completed files move into the configured
//! downloads folder under a unique name; obexd writes into its own root first.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use zbus::export::futures_core::Stream;
use zbus::names::InterfaceName;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue};

use crate::modules::bluetooth::service::model::ActionError;

/// Resolves the live destination folder for completed transfers.
pub type DownloadsProvider = Arc<dyn Fn() -> PathBuf + Send + Sync>;

pub(crate) const OBEX_SERVICE: &str = "org.bluez.obex";
pub(crate) const OBEX_MANAGER_PATH: &str = "/org/bluez/obex";
pub(crate) const OBEX_MANAGER_IFACE: &str = "org.bluez.obex.AgentManager1";
pub(crate) const OBEX_AGENT_PATH: &str = "/org/omynix/omnbar/obex";
pub(crate) const OBEX_TRANSFER_IFACE: &str = "org.bluez.obex.Transfer1";
pub(crate) const OBEX_SESSION_IFACE: &str = "org.bluez.obex.Session1";

/// Status of one incoming transfer, mirrored from `org.bluez.obex.Transfer1.Status`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferStatus {
    Queued,
    Active,
    Complete,
    Error,
    Canceled,
}

impl TransferStatus {
    pub fn from_wire(value: &str) -> Self {
        match value.to_ascii_lowercase().as_str() {
            "queued" => Self::Queued,
            "active" => Self::Active,
            "complete" => Self::Complete,
            "canceled" | "cancelled" => Self::Canceled,
            "error" => Self::Error,
            _ => Self::Error,
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Complete | Self::Error | Self::Canceled)
    }
}

/// The prompt shown before accepting an incoming file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferPrompt {
    pub id: u64,
    /// The `org.bluez.obex.Transfer1` object path.
    pub transfer: String,
    /// Remote Bluetooth address from `Session1.Destination`.
    pub address: String,
    pub filename: String,
    pub size: Option<u64>,
}

/// One accepted transfer and its live progress.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transfer {
    pub transfer: String,
    pub address: String,
    pub filename: String,
    pub size: Option<u64>,
    pub transferred: u64,
    pub status: TransferStatus,
    /// Final path in the user's Downloads folder once the transfer completed.
    pub destination: Option<String>,
}

/// Events pushed from the OBEX agent to the provider.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ObexEvent {
    Prompt(TransferPrompt),
    PromptCanceled(Vec<u64>),
    Progress(Transfer),
}

/// The user's answer to one push request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferAnswer {
    Accept,
    Reject,
}

/// D-Bus errors returned to `obexd` by our agent.
#[derive(Debug, PartialEq, Eq, zbus::DBusError)]
#[zbus(prefix = "org.bluez.obex.Error")]
pub enum ObexError {
    Rejected,
    Canceled,
}

struct Pending {
    sender: async_channel::Sender<TransferAnswer>,
    #[cfg(test)]
    prompt: TransferPrompt,
}

struct Inner {
    next_id: AtomicU64,
    pending: Mutex<HashMap<u64, Pending>>,
    events_tx: async_channel::Sender<ObexEvent>,
    events_rx: async_channel::Receiver<ObexEvent>,
    connection: Mutex<Option<zbus::blocking::Connection>>,
    downloads: DownloadsProvider,
}

fn lock_pending(inner: &Inner) -> MutexGuard<'_, HashMap<u64, Pending>> {
    inner
        .pending
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
}

impl Inner {
    fn cancel_all(&self) {
        let removed = {
            let mut pending = lock_pending(self);
            let removed = std::mem::take(&mut *pending);
            let mut ids: Vec<u64> = removed.keys().copied().collect();
            ids.sort_unstable();
            if !ids.is_empty() {
                let _ = self.events_tx.try_send(ObexEvent::PromptCanceled(ids));
            }
            removed
        };
        drop(removed);
    }
}

/// The provider-side end of the OBEX agent protocol.
#[derive(Clone)]
pub struct ObexClient {
    inner: Arc<Inner>,
}

impl ObexClient {
    /// Receives the next ordered OBEX event without waiting.
    #[cfg(test)]
    pub fn try_recv(&self) -> Result<ObexEvent, async_channel::TryRecvError> {
        self.inner.events_rx.try_recv()
    }

    /// Receives the next ordered OBEX event from a blocking thread.
    pub fn recv_blocking(&self) -> Result<ObexEvent, async_channel::RecvError> {
        self.inner.events_rx.recv_blocking()
    }

    /// Sends the user's answer for one prompt. Returns false when the request is
    /// no longer pending (canceled, released or already answered).
    pub fn answer(&self, id: u64, answer: TransferAnswer) -> bool {
        let entry = lock_pending(&self.inner).remove(&id);
        match entry {
            Some(entry) => entry.sender.try_send(answer).is_ok(),
            None => false,
        }
    }

    /// Cancels an active transfer on the same connection that owns the agent.
    pub fn cancel_transfer(&self, transfer: &str) -> Result<(), ActionError> {
        let conn = self
            .inner
            .connection
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone()
            .ok_or_else(|| ActionError::new("OBEX agent connection is not ready"))?;
        let path = ObjectPath::try_from(transfer)
            .map_err(|err| ActionError::new(format!("invalid OBEX transfer path: {err}")))?
            .to_owned();
        let proxy = zbus::blocking::Proxy::new_owned(conn, OBEX_SERVICE, path, OBEX_TRANSFER_IFACE)
            .map_err(|err| ActionError::new(err.to_string()))?;
        let _: () = proxy
            .call("Cancel", &())
            .map_err(|err| ActionError::new(err.to_string()))?;
        Ok(())
    }

    /// Cancels pending requests and closes the ordered event queue.
    pub fn close(&self) {
        self.inner.events_rx.close();
        self.inner.cancel_all();
    }

    #[cfg(test)]
    pub(crate) fn pretend_pending(&self, prompt: TransferPrompt) {
        let (sender, receiver) = async_channel::bounded(1);
        // Keep the receiver alive in a detached thread that simply drains it.
        std::thread::spawn(move || {
            let _ = receiver.recv_blocking();
        });
        lock_pending(&self.inner).insert(
            prompt.id,
            Pending {
                sender,
                prompt,
            },
        );
    }

    #[cfg(test)]
    pub fn pending_prompts(&self) -> Vec<TransferPrompt> {
        let pending = lock_pending(&self.inner);
        let mut prompts: Vec<TransferPrompt> =
            pending.values().map(|entry| entry.prompt.clone()).collect();
        prompts.sort_by_key(|prompt| prompt.id);
        prompts
    }
}

/// The BlueZ `org.bluez.obex.Agent1` object.
#[derive(Clone)]
pub struct ObexHost {
    inner: Arc<Inner>,
}

impl ObexHost {
    pub(crate) fn set_connection(&self, conn: zbus::blocking::Connection) {
        *self
            .inner
            .connection
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()) = Some(conn);
    }

    pub(crate) fn cancel_all(&self) {
        self.inner.cancel_all();
    }

    fn request_prompt(&self, prompt: TransferPrompt) -> Option<async_channel::Receiver<TransferAnswer>> {
        let id = prompt.id;
        let (sender, receiver) = async_channel::bounded(1);
        let mut pending = lock_pending(&self.inner);
        pending.insert(
            id,
            Pending {
                sender,
                #[cfg(test)]
                prompt: prompt.clone(),
            },
        );
        if self
            .inner
            .events_tx
            .try_send(ObexEvent::Prompt(prompt))
            .is_err()
        {
            pending.remove(&id);
            return None;
        }
        Some(receiver)
    }

    fn choose_source(&self, root: &Path, filename: &str) -> Result<PathBuf, ObexError> {
        std::fs::create_dir_all(root).map_err(|err| {
            eprintln!(
                "omn-bar: bluetooth: cannot create {}: {err}",
                root.display()
            );
            ObexError::Rejected
        })?;
        Ok(unique_path(root, filename))
    }

    async fn watch_transfer(
        &self,
        conn: &zbus::Connection,
        prompt: TransferPrompt,
        source: PathBuf,
    ) -> Result<(), String> {
        let properties = zbus::Proxy::new_owned(
            conn.clone(),
            OBEX_SERVICE,
            prompt.transfer.clone(),
            "org.freedesktop.DBus.Properties",
        )
        .await
        .map_err(|err| err.to_string())?;
        let stream = properties
            .receive_signal("PropertiesChanged")
            .await
            .map_err(|err| err.to_string())?;
        let manager = zbus::Proxy::new_owned(
            conn.clone(),
            OBEX_SERVICE,
            "/",
            "org.freedesktop.DBus.ObjectManager",
        )
        .await
        .map_err(|err| err.to_string())?;
        let removed_stream = manager
            .receive_signal("InterfacesRemoved")
            .await
            .map_err(|err| err.to_string())?;
        let events = self.inner.events_tx.clone();
        let downloads = Arc::clone(&self.inner.downloads);
        let finished = Arc::new(AtomicBool::new(false));
        // A transfer can disappear from the object manager without ever reaching
        // "active" (for example a forbidden or failed PUT); treat that as an error.
        {
            let events = events.clone();
            let prompt = prompt.clone();
            let source = source.clone();
            let finished = finished.clone();
            conn.executor()
                .spawn(
                    async move {
                        let mut removed_stream = std::pin::pin!(removed_stream);
                        loop {
                            let Some(message) = std::future::poll_fn(|cx| {
                                std::pin::Pin::new(&mut removed_stream).poll_next(cx)
                            })
                            .await
                            else {
                                break;
                            };
                            let Ok((path, interfaces)) = message
                                .body()
                                .deserialize::<(OwnedObjectPath, Vec<String>)>()
                            else {
                                continue;
                            };
                            if path.as_str() != prompt.transfer
                                || !interfaces.iter().any(|name| name == OBEX_TRANSFER_IFACE)
                            {
                                continue;
                            }
                            if finished.swap(true, Ordering::SeqCst) {
                                return;
                            }
                            let _ = std::fs::remove_file(&source);
                            let _ = events
                                .send(ObexEvent::Progress(Transfer {
                                    transfer: prompt.transfer.clone(),
                                    address: prompt.address.clone(),
                                    filename: prompt.filename.clone(),
                                    size: prompt.size,
                                    transferred: 0,
                                    status: TransferStatus::Error,
                                    destination: None,
                                }))
                                .await;
                            return;
                        }
                    },
                    "obex-transfer-removed",
                )
                .detach();
        }
        conn.executor()
            .spawn(
                async move {
                    let mut stream = std::pin::pin!(stream);
                    let mut status = TransferStatus::Queued;
                    let mut transferred = 0u64;
                    let mut size = prompt.size;
                    let mut filename = prompt.filename.clone();
                    let mut destination = None;
                    loop {
                        let Some(message) = std::future::poll_fn(|cx| {
                            std::pin::Pin::new(&mut stream).poll_next(cx)
                        })
                        .await
                        else {
                            break;
                        };
                        let Ok((interface, changed, _)) = message.body().deserialize::<(
                            String,
                            HashMap<String, OwnedValue>,
                            Vec<String>,
                        )>() else {
                            continue;
                        };
                        if interface != OBEX_TRANSFER_IFACE {
                            continue;
                        }
                        let mut moved = false;
                        if let Some(value) = changed.get("Status") {
                            status = TransferStatus::from_wire(&value_string(value));
                            moved = true;
                        }
                        if let Some(value) = changed.get("Transferred")
                            && let Some(bytes) = value_u64(value)
                        {
                            transferred = bytes;
                            moved = true;
                        }
                        if let Some(value) = changed.get("Size")
                            && let Some(bytes) = value_u64(value)
                        {
                            size = Some(bytes);
                            moved = true;
                        }
                        if status == TransferStatus::Complete && moved {
                            match finish_completed(&downloads, &source, &prompt.filename) {
                                Ok(saved) => {
                                    filename = saved
                                        .file_name()
                                        .and_then(|name| name.to_str())
                                        .map(str::to_owned)
                                        .unwrap_or_else(|| prompt.filename.clone());
                                    destination =
                                        Some(saved.to_string_lossy().into_owned());
                                }
                                Err(err) => {
                                    eprintln!("omn-bar: bluetooth: OBEX save: {err}");
                                    let _ = std::fs::remove_file(&source);
                                    status = TransferStatus::Error;
                                    destination = None;
                                }
                            }
                        } else if matches!(status, TransferStatus::Error | TransferStatus::Canceled)
                            && moved
                        {
                            let _ = std::fs::remove_file(&source);
                            destination = None;
                        }
                        if moved {
                            if status.is_terminal() {
                                finished.store(true, Ordering::SeqCst);
                            }
                            let event = ObexEvent::Progress(Transfer {
                                transfer: prompt.transfer.clone(),
                                address: prompt.address.clone(),
                                filename: filename.clone(),
                                size,
                                transferred,
                                status,
                                destination: destination.clone(),
                            });
                            if events.send(event).await.is_err() {
                                return;
                            }
                        }
                        if status.is_terminal() {
                            break;
                        }
                    }
                    if !status.is_terminal() && !finished.swap(true, Ordering::SeqCst) {
                        let _ = std::fs::remove_file(&source);
                        let _ = events
                            .send(ObexEvent::Progress(Transfer {
                                transfer: prompt.transfer.clone(),
                                address: prompt.address.clone(),
                                filename,
                                size,
                                transferred,
                                status: TransferStatus::Error,
                                destination: None,
                            }))
                            .await;
                    }
                },
                "obex-transfer-progress",
            )
            .detach();
        Ok(())
    }
}

fn value_string(value: &OwnedValue) -> String {
    value
        .try_clone()
        .ok()
        .and_then(|value| String::try_from(value).ok())
        .unwrap_or_default()
}

fn value_u64(value: &OwnedValue) -> Option<u64> {
    let value = value.try_clone().ok()?;
    u64::try_from(value).ok()
}

fn prop_string(props: &HashMap<String, OwnedValue>, key: &str) -> Option<String> {
    props.get(key).map(value_string)
}

fn prop_u64(props: &HashMap<String, OwnedValue>, key: &str) -> Option<u64> {
    props.get(key).and_then(value_u64)
}

fn prop_path(props: &HashMap<String, OwnedValue>, key: &str) -> Option<String> {
    let value = props.get(key)?.try_clone().ok()?;
    OwnedObjectPath::try_from(value)
        .ok()
        .map(|path| path.to_string())
}

async fn get_properties(
    conn: &zbus::Connection,
    path: &str,
    interface: &str,
) -> Result<HashMap<String, OwnedValue>, String> {
    let proxy = zbus::Proxy::new_owned(
        conn.clone(),
        OBEX_SERVICE,
        path.to_owned(),
        "org.freedesktop.DBus.Properties",
    )
    .await
    .map_err(|err| err.to_string())?;
    let iface = InterfaceName::try_from(interface).map_err(|err| err.to_string())?;
    proxy
        .call("GetAll", &(iface,))
        .await
        .map_err(|err| err.to_string())
}

struct IncomingInfo {
    address: String,
    filename: String,
    size: Option<u64>,
    root: PathBuf,
}

fn default_obex_root() -> PathBuf {
    if let Some(cache) = std::env::var_os("XDG_CACHE_HOME") {
        return PathBuf::from(cache).join("obexd");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".cache").join("obexd");
    }
    std::env::temp_dir().join("obexd")
}

async fn read_incoming_info(
    conn: &zbus::Connection,
    transfer: &str,
) -> Result<IncomingInfo, String> {
    let props = get_properties(conn, transfer, OBEX_TRANSFER_IFACE).await?;
    let filename = prop_string(&props, "Name")
        .or_else(|| prop_string(&props, "Filename").map(|path| safe_filename(&path)))
        .unwrap_or_else(|| "file".to_owned());
    let size = prop_u64(&props, "Size");
    let mut address = String::new();
    let mut root = default_obex_root();
    if let Some(session) = prop_path(&props, "Session") {
        match get_properties(conn, &session, OBEX_SESSION_IFACE).await {
            Ok(session_props) => {
                address = prop_string(&session_props, "Destination").unwrap_or_default();
                if let Some(value) = prop_string(&session_props, "Root")
                    && !value.trim().is_empty()
                {
                    root = PathBuf::from(value);
                }
            }
            Err(err) => {
                eprintln!("omn-bar: bluetooth: OBEX session properties: {err}");
            }
        }
    }
    Ok(IncomingInfo {
        address,
        filename,
        size,
        root,
    })
}

/// Keeps only the base filename and strips control characters; never empty.
pub fn safe_filename(name: &str) -> String {
    let base = Path::new(name)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");
    let cleaned: String = base.chars().filter(|ch| !ch.is_control()).collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "file".to_owned()
    } else {
        cleaned.to_owned()
    }
}

/// Picks a non-existing destination in `dir`, adding ` (1)`, ` (2)`… if needed.
pub fn unique_path(dir: &Path, filename: &str) -> PathBuf {
    let name = safe_filename(filename);
    let candidate = dir.join(&name);
    if !candidate.exists() {
        return candidate;
    }
    let path = Path::new(&name);
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(&name);
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| format!(".{extension}"))
        .unwrap_or_default();
    for index in 1..=9999 {
        let candidate = dir.join(format!("{stem} ({index}){extension}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{stem} (new){extension}"))
}

/// Moves a completed push out of obexd's root into the user's Downloads folder,
/// keeping the name unique and falling back to copy+remove across filesystems.
pub fn finalize_completed(
    source: &Path,
    downloads: &Path,
    filename: &str,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(downloads).map_err(|err| err.to_string())?;
    let destination = unique_path(downloads, filename);
    match std::fs::rename(source, &destination) {
        Ok(()) => Ok(destination),
        Err(_) => {
            std::fs::copy(source, &destination).map_err(|err| err.to_string())?;
            let _ = std::fs::remove_file(source);
            Ok(destination)
        }
    }
}

/// Resolves the downloads folder once at completion and moves the file there.
fn finish_completed(
    downloads: &DownloadsProvider,
    source: &Path,
    filename: &str,
) -> Result<PathBuf, String> {
    let folder = (downloads)();
    finalize_completed(source, &folder, filename)
}

/// Creates the linked provider client and OBEX agent host with a live destination provider.
pub fn obex_channels_with(downloads: DownloadsProvider) -> (ObexClient, ObexHost) {
    let (events_tx, events_rx) = async_channel::unbounded();
    let inner = Arc::new(Inner {
        next_id: AtomicU64::new(1),
        pending: Mutex::new(HashMap::new()),
        events_tx,
        events_rx,
        connection: Mutex::new(None),
        downloads,
    });
    (
        ObexClient {
            inner: inner.clone(),
        },
        ObexHost { inner },
    )
}

#[zbus::interface(name = "org.bluez.obex.Agent1")]
impl ObexHost {
    #[zbus(name = "AuthorizePush")]
    async fn authorize_push(
        &self,
        transfer: ObjectPath<'_>,
        #[zbus(connection)] conn: &zbus::Connection,
    ) -> Result<String, ObexError> {
        let transfer_path = transfer.as_str().to_owned();
        let info = match read_incoming_info(conn, &transfer_path).await {
            Ok(info) => info,
            Err(err) => {
                eprintln!("omn-bar: bluetooth: OBEX push metadata: {err}");
                return Err(ObexError::Rejected);
            }
        };
        let prompt = TransferPrompt {
            id: self.inner.next_id.fetch_add(1, Ordering::Relaxed),
            transfer: transfer_path,
            address: info.address,
            filename: safe_filename(&info.filename),
            size: info.size,
        };
        let Some(receiver) = self.request_prompt(prompt.clone()) else {
            return Err(ObexError::Canceled);
        };
        let answer = receiver.recv().await.map_err(|_| ObexError::Canceled)?;
        match answer {
            TransferAnswer::Reject => Err(ObexError::Rejected),
            TransferAnswer::Accept => {
                // obexd only writes inside its configured root (usually
                // ~/.cache/obexd); save there and move to the configured
                // downloads folder when the transfer completes.
                let source = self.choose_source(&info.root, &prompt.filename)?;
                if let Err(err) = self.watch_transfer(conn, prompt, source.clone()).await {
                    eprintln!("omn-bar: bluetooth: OBEX progress watcher: {err}");
                }
                Ok(source.to_string_lossy().into_owned())
            }
        }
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
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "omn-bar-obex-{tag}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        drop(std::fs::remove_dir_all(&dir));
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn filename_is_reduced_to_a_safe_base_name() {
        assert_eq!(safe_filename("../etc/passwd"), "passwd");
        assert_eq!(safe_filename(".."), "file");
        assert_eq!(safe_filename("  evil\nname.jpg  "), "evilname.jpg");
        assert_eq!(safe_filename("IMG_1.jpg"), "IMG_1.jpg");
    }

    #[test]
    fn unique_path_never_overwrites_an_existing_download() {
        let dir = temp_dir("unique");
        let first = unique_path(&dir, "photo.jpg");
        assert_eq!(first, dir.join("photo.jpg"));
        std::fs::write(&first, b"one").expect("seed file");
        let second = unique_path(&dir, "photo.jpg");
        assert_eq!(second, dir.join("photo (1).jpg"));
        std::fs::write(&second, b"two").expect("seed file");
        assert_eq!(unique_path(&dir, "photo.jpg"), dir.join("photo (2).jpg"));
        drop(std::fs::remove_dir_all(&dir));
    }

    #[test]
    fn completed_push_is_moved_into_downloads_without_overwriting() {
        let root = temp_dir("root");
        let downloads = temp_dir("downloads");
        let source = root.join("photo.jpg");
        std::fs::write(&source, b"payload").expect("source");
        std::fs::write(downloads.join("photo.jpg"), b"existing").expect("existing");
        let saved = finalize_completed(&source, &downloads, "photo.jpg").expect("moved");
        assert_eq!(saved, downloads.join("photo (1).jpg"));
        assert!(!source.exists(), "the cache copy is moved, not left behind");
        assert_eq!(std::fs::read(&saved).expect("saved bytes"), b"payload");
        assert_eq!(
            std::fs::read(downloads.join("photo.jpg")).expect("existing bytes"),
            b"existing"
        );
        drop(std::fs::remove_dir_all(&root));
        drop(std::fs::remove_dir_all(&downloads));
    }

    #[test]
    fn completion_resolves_the_downloads_folder_from_the_live_provider() {
        let root = temp_dir("live-root");
        let first = temp_dir("live-a");
        let second_parent = temp_dir("live-b-parent");
        let second = second_parent.join("incoming");
        std::fs::write(first.join("dup.jpg"), b"existing").expect("existing");
        let active = Arc::new(std::sync::RwLock::new(first.clone()));
        let provider: DownloadsProvider = {
            let active = active.clone();
            Arc::new(move || active.read().expect("active folder").clone())
        };
        let dup = root.join("dup.jpg");
        std::fs::write(&dup, b"new").expect("source");
        let saved = finish_completed(&provider, &dup, "dup.jpg").expect("moved");
        assert_eq!(saved, first.join("dup (1).jpg"));
        assert_eq!(std::fs::read(&saved).unwrap(), b"new");
        assert_eq!(
            std::fs::read(first.join("dup.jpg")).unwrap(),
            b"existing"
        );

        *active.write().expect("switch folder") = second.clone();
        let two = root.join("two.jpg");
        std::fs::write(&two, b"two").expect("source");
        let saved = finish_completed(&provider, &two, "two.jpg").expect("moved");
        assert_eq!(saved, second.join("two.jpg"));
        assert!(second.is_dir(), "the missing folder is created at completion");
        assert_eq!(std::fs::read(&saved).unwrap(), b"two");

        let (client, host) = obex_channels_with(provider);
        assert_eq!(client.pending_prompts(), Vec::new());
        drop(host);
        drop(std::fs::remove_dir_all(&root));
        drop(std::fs::remove_dir_all(&first));
        drop(std::fs::remove_dir_all(&second_parent));
    }

    #[test]
    fn prompt_accept_reject_and_cancel_flow_through_the_channel() {
        let dir = temp_dir("prompt");
        let downloads_dir = dir.clone();
        let (client, host) = obex_channels_with(Arc::new(move || downloads_dir.clone()));
        let prompt = TransferPrompt {
            id: 1,
            transfer: "/org/bluez/obex/server/session0/transfer0".to_owned(),
            address: "50:2F:BB:15:96:DD".to_owned(),
            filename: "photo.jpg".to_owned(),
            size: Some(42),
        };
        let receiver = host.request_prompt(prompt.clone()).expect("prompt queued");
        assert_eq!(client.try_recv().expect("prompt event"), ObexEvent::Prompt(prompt.clone()));
        assert!(client.answer(1, TransferAnswer::Accept));
        assert_eq!(
            receiver.recv_blocking().expect("answer"),
            TransferAnswer::Accept
        );
        assert_eq!(client.pending_prompts(), Vec::new());

        let second = TransferPrompt {
            id: 2,
            ..prompt
        };
        let receiver = host.request_prompt(second).expect("prompt queued");
        assert_eq!(client.pending_prompts().len(), 1);
        host.cancel_all();
        assert!(receiver.recv_blocking().is_err());
        match client.try_recv().expect("event") {
            ObexEvent::Prompt(_) => {}
            other => panic!("expected prompt, got {other:?}"),
        }
        match client.try_recv().expect("canceled") {
            ObexEvent::PromptCanceled(ids) => assert_eq!(ids, vec![2]),
            other => panic!("expected canceled, got {other:?}"),
        }
        drop(std::fs::remove_dir_all(&dir));
    }

    #[test]
    fn transfer_progress_updates_keep_metadata_and_status() {
        let value = |text: &str| {
            OwnedValue::try_from(zbus::zvariant::Value::from(text.to_owned())).expect("value")
        };
        let props: HashMap<String, OwnedValue> = [
            ("Status", value("active")),
            ("Transferred", OwnedValue::from(10u64)),
            ("Size", OwnedValue::from(100u64)),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect();
        assert_eq!(
            prop_string(&props, "Status").as_deref(),
            Some("active")
        );
        assert_eq!(prop_u64(&props, "Transferred"), Some(10));
        assert_eq!(prop_u64(&props, "Size"), Some(100));
        assert_eq!(TransferStatus::from_wire("complete"), TransferStatus::Complete);
        assert_eq!(TransferStatus::from_wire("error"), TransferStatus::Error);
        assert_eq!(TransferStatus::from_wire("bogus"), TransferStatus::Error);
        assert!(TransferStatus::Complete.is_terminal());
        assert!(!TransferStatus::Active.is_terminal());
    }

    #[test]
    fn obex_errors_use_the_obex_error_namespace() {
        use zbus::DBusError;
        assert_eq!(ObexError::Rejected.name().as_str(), "org.bluez.obex.Error.Rejected");
        assert_eq!(ObexError::Canceled.name().as_str(), "org.bluez.obex.Error.Canceled");
    }
}
