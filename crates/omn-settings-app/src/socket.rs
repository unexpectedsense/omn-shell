//! The single-instance activation socket: a second `omn-settings-app` sends `focus`, the first
//! one receives it on its socket thread and focuses its window.
//!
//! The socket is `$OMN_SETTINGS_SOCKET` when set, else `$XDG_RUNTIME_DIR/omn-settings.sock`.
//! Without a runtime folder the window still opens; the failed activation channel only logs once.

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[cfg(unix)]
use std::io::{BufRead, BufReader, Write};

/// The message a second invocation sends.
pub(crate) const FOCUS: &str = "focus";

/// The socket's path: `$OMN_SETTINGS_SOCKET`, else `$XDG_RUNTIME_DIR/omn-settings.sock`.
pub(crate) fn path() -> Option<PathBuf> {
    path_from(
        std::env::var_os("OMN_SETTINGS_SOCKET").as_deref(),
        std::env::var_os("XDG_RUNTIME_DIR").as_deref(),
    )
}

/// [`path`] over the two values it reads, so tests decide them instead of the environment.
fn path_from(explicit: Option<&OsStr>, runtime: Option<&OsStr>) -> Option<PathBuf> {
    if let Some(path) = explicit.filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(path));
    }
    let runtime = runtime.filter(|folder| !folder.is_empty())?;
    Some(PathBuf::from(runtime).join("omn-settings.sock"))
}

/// Sends `focus` to the running settings window and waits for its answer.
#[cfg(unix)]
pub(crate) fn client_focus(path: &Path) -> io::Result<String> {
    let mut stream = std::os::unix::net::UnixStream::connect(path)?;
    stream.write_all(FOCUS.as_bytes())?;
    stream.write_all(b"\n")?;
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply)?;
    let reply = reply.trim_end();
    if reply.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "the socket is there but the settings window did not answer",
        ));
    }
    Ok(reply.to_owned())
}

/// Non-unix builds have no activation socket; the window still opens.
#[cfg(not(unix))]
pub(crate) fn client_focus(_path: &Path) -> io::Result<String> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "the activation socket is unix only",
    ))
}

/// Binds `path` and calls `on_focus` for every `focus` line, on a thread of its own.
///
/// A live window keeps its socket and this returns `AddrInUse`; a stale file left by a dead
/// window is removed and taken over. Unknown lines answer `unknown` and call nothing.
#[cfg(unix)]
pub(crate) fn serve(
    path: &Path,
    on_focus: impl Fn() + Send + Sync + 'static,
) -> io::Result<()> {
    use std::os::unix::net::{UnixListener, UnixStream};

    if UnixStream::connect(path).is_ok() {
        return Err(io::Error::new(
            io::ErrorKind::AddrInUse,
            format!(
                "a settings window is already listening at {}",
                path.display()
            ),
        ));
    }
    if let Some(folder) = path.parent()
        && !folder.as_os_str().is_empty()
    {
        std::fs::create_dir_all(folder)?;
    }
    if let Err(err) = std::fs::remove_file(path)
        && err.kind() != io::ErrorKind::NotFound
    {
        return Err(err);
    }
    let listener = UnixListener::bind(path)?;
    let on_focus = Arc::new(on_focus);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut line = String::new();
            if BufReader::new(&stream).read_line(&mut line).is_err() {
                continue;
            }
            let reply = if line.trim() == FOCUS {
                on_focus();
                "focused"
            } else {
                "unknown"
            };
            answer(&mut stream, reply).unwrap_or(());
        }
    });
    Ok(())
}

#[cfg(unix)]
fn answer(stream: &mut std::os::unix::net::UnixStream, reply: &str) -> io::Result<()> {
    stream.write_all(reply.as_bytes())?;
    stream.write_all(b"\n")?;
    stream.flush()
}

/// Non-unix builds cannot serve the activation socket.
#[cfg(not(unix))]
pub(crate) fn serve(
    _path: &Path,
    _on_focus: impl Fn() + Send + Sync + 'static,
) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "the activation socket is unix only",
    ))
}

/// Starts the socket for the running window, logging once when it cannot be made.
pub(crate) fn start(on_focus: impl Fn() + Send + Sync + 'static) {
    if !start_at(on_focus, path()) {}
}

/// [`start`] over an explicit path, so tests prove the missing-path branch without touching the
/// environment. Returns whether the socket bound.
pub(crate) fn start_at(
    on_focus: impl Fn() + Send + Sync + 'static,
    path: Option<PathBuf>,
) -> bool {
    let Some(path) = path else {
        eprintln!(
            "omn-settings-app: no activation socket: set $XDG_RUNTIME_DIR or $OMN_SETTINGS_SOCKET"
        );
        return false;
    };
    if let Err(err) = serve(&path, on_focus) {
        eprintln!(
            "omn-settings-app: no activation socket at {}: {err}",
            path.display()
        );
        return false;
    }
    true
}

/// The `focus` client mode: answered exits 0, no listener exits 1, unknown exits 2.
pub(crate) fn client_mode(name: &str) -> i32 {
    command_exit(name, path().as_deref())
}

fn command_exit(name: &str, path: Option<&Path>) -> i32 {
    if name != FOCUS {
        eprintln!("omn-settings-app: unknown command `{name}`; try `{FOCUS}`");
        return 2;
    }
    let Some(path) = path else {
        eprintln!("omn-settings-app: no activation socket: set $XDG_RUNTIME_DIR or $OMN_SETTINGS_SOCKET");
        return 1;
    };
    match client_focus(path) {
        Ok(reply) => {
            println!("{reply}");
            0
        }
        Err(err) => {
            eprintln!(
                "omn-settings-app: no settings window listening at {}: {err}",
                path.display()
            );
            1
        }
    }
}

/// Whether another settings instance is already listening and has taken focus.
pub(crate) fn focus_existing() -> bool {
    path().is_some_and(|path| client_focus(&path).is_ok())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

    use super::*;

    static NEXT: AtomicU64 = AtomicU64::new(1);

    fn temp_socket(name: &str) -> PathBuf {
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "omn-settings-app-{name}-{}-{serial}.sock",
            std::process::id()
        ))
    }

    #[test]
    fn the_socket_sits_in_the_runtime_folder() {
        let runtime = OsStr::new("/run/user/1000");
        let path = path_from(None, Some(runtime)).expect("a runtime folder");
        assert!(path.ends_with("omn-settings.sock"), "{}", path.display());
        assert_eq!(
            path_from(Some(OsStr::new("/tmp/x.sock")), Some(runtime)),
            Some(PathBuf::from("/tmp/x.sock"))
        );
    }

    #[test]
    fn without_a_runtime_folder_there_is_no_socket() {
        assert_eq!(path_from(None, None), None);
        assert_eq!(path_from(Some(OsStr::new("")), None), None);
        assert!(!start_at(|| {}, None));
    }

    #[test]
    fn a_focus_message_reaches_the_callback_and_answers() {
        let path = temp_socket("focus");
        let calls = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&calls);
        serve(&path, move || {
            count.fetch_add(1, Ordering::SeqCst);
        })
        .expect("the socket binds");
        assert_eq!(client_focus(&path).unwrap(), "focused");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(client_focus(&path).unwrap(), "focused");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn an_unknown_line_answers_and_calls_nothing() {
        use std::io::{BufRead, BufReader, Write};

        let path = temp_socket("unknown");
        let calls = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&calls);
        serve(&path, move || {
            count.fetch_add(1, Ordering::SeqCst);
        })
        .expect("the socket binds");
        let mut stream = std::os::unix::net::UnixStream::connect(&path).expect("connect");
        stream.write_all(b"hola\n").expect("write");
        let mut reply = String::new();
        BufReader::new(stream).read_line(&mut reply).expect("read");
        assert_eq!(reply.trim(), "unknown");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_stale_socket_file_is_taken_over() {
        let path = temp_socket("stale");
        std::fs::write(&path, b"").expect("a stale file");
        serve(&path, || {}).expect("the old file does not stop the bind");
        assert_eq!(client_focus(&path).unwrap(), "focused");
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_live_window_keeps_its_socket() {
        let path = temp_socket("taken");
        serve(&path, || {}).expect("the first window binds");
        let err = serve(&path, || {}).expect_err("the second window refuses");
        assert!(err.to_string().contains("listening"), "{err}");
        assert_eq!(client_focus(&path).unwrap(), "focused");
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn client_exit_codes_map_answered_missing_and_unknown() {
        let path = temp_socket("exit");
        assert_eq!(command_exit("focus", Some(&path)), 1);
        assert_eq!(command_exit("focus", None), 1);
        assert_eq!(command_exit("hola", Some(&path)), 2);
        assert_eq!(command_exit("hola", None), 2);
        serve(&path, || {}).expect("the socket binds");
        assert_eq!(command_exit("focus", Some(&path)), 0);
        std::fs::remove_file(&path).ok();
    }
}
