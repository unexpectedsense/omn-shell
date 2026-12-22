//! The dock's control socket: one line in, one line out, so a shortcut or script can show, hide,
//! toggle or query the dock that is already running.
//!
//! The same binary is both ends. Started with a command it is the client (`omn-dock toggle`);
//! started with no command it is the dock and serves the socket on its own thread. `show`, `hide`,
//! `toggle` and `status` go in, `shown` or `hidden` (the effective aggregate state after the
//! command) comes back.
//!
//! The socket is `$OMN_DOCK_SOCKET` when set, else `$XDG_RUNTIME_DIR/omn-dock.sock`. Without a
//! runtime folder there is no socket and the dock runs anyway: a control channel that cannot be
//! made costs a line on stderr, never a dock that refuses to start.

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[cfg(unix)]
use std::io::{BufRead, BufReader, Write};

use super::row::Hub;

/// The commands the socket carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    /// Show every selected content display, clearing manual and auto-hide.
    Show,
    /// Hide every display manually, freeing the reserved zone.
    Hide,
    /// Hide all when any selected content display is effectively visible, otherwise show all.
    Toggle,
    /// Ask for the effective aggregate state.
    Status,
}

impl Command {
    /// Every command, in the order the client lists them.
    pub(crate) const NAMES: [&'static str; 4] = ["show", "hide", "toggle", "status"];

    /// The command a line asks for, or `None` when nothing is called that.
    pub(crate) fn from_name(name: &str) -> Option<Command> {
        match name {
            "show" => Some(Command::Show),
            "hide" => Some(Command::Hide),
            "toggle" => Some(Command::Toggle),
            "status" => Some(Command::Status),
            _ => None,
        }
    }

    /// The name the line carries.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Command::Show => "show",
            Command::Hide => "hide",
            Command::Toggle => "toggle",
            Command::Status => "status",
        }
    }
}

/// The surface the socket thread drives: the hub's process-wide visibility commands.
pub(crate) trait Control: Send + Sync {
    fn show(&self);
    fn hide(&self);
    fn toggle(&self) -> bool;
    fn shown(&self) -> bool;
}

impl Control for Hub {
    fn show(&self) {
        Hub::show(self);
    }

    fn hide(&self) {
        Hub::hide(self);
    }

    fn toggle(&self) -> bool {
        Hub::toggle(self)
    }

    fn shown(&self) -> bool {
        Hub::shown(self)
    }
}

/// The socket's path: `$OMN_DOCK_SOCKET`, else `$XDG_RUNTIME_DIR/omn-dock.sock`. `None` when neither
/// is set, so the dock runs without a socket rather than writing to a world-writable folder.
pub(crate) fn path() -> Option<PathBuf> {
    path_from(
        std::env::var_os("OMN_DOCK_SOCKET").as_deref(),
        std::env::var_os("XDG_RUNTIME_DIR").as_deref(),
    )
}

/// [`path`] over the two values it reads, so a test decides them instead of the environment. Both
/// are a whole path or a folder, never the other, and an empty value counts as unset.
fn path_from(explicit: Option<&OsStr>, runtime: Option<&OsStr>) -> Option<PathBuf> {
    if let Some(path) = explicit.filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(path));
    }
    let runtime = runtime.filter(|folder| !folder.is_empty())?;
    Some(PathBuf::from(runtime).join("omn-dock.sock"))
}

/// Sends `command` to the dock listening on `path` and returns its reply, one line without the
/// newline. A connection that closes without a reply is an error: a shortcut that changes nothing
/// and says nothing is worse than one that fails out loud.
#[cfg(unix)]
pub(crate) fn client(path: &Path, command: Command) -> io::Result<String> {
    let mut stream = std::os::unix::net::UnixStream::connect(path)?;
    stream.write_all(command.name().as_bytes())?;
    stream.write_all(b"\n")?;
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply)?;
    let reply = reply.trim_end();
    if reply.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "the socket is there but the dock did not answer",
        ));
    }
    Ok(reply.to_owned())
}

/// A platform without unix sockets has no control socket; the dock says so once and draws anyway.
#[cfg(not(unix))]
pub(crate) fn client(_path: &Path, _command: Command) -> io::Result<String> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "the control socket is unix only",
    ))
}

/// Listens on `path` and drives `control` for every command that arrives, on a thread of its own,
/// so the frame loop never touches the socket. The bind happens on the calling thread, so a path
/// that cannot be taken is returned rather than lost in the thread. A dock already answering on
/// `path` keeps its socket and this returns an error naming it; a file left behind by a dock that
/// died is removed and taken over. Every connection is one line in, one line out, and the reply
/// is the effective aggregate state after the command.
#[cfg(unix)]
pub(crate) fn serve(path: &Path, control: Arc<dyn Control>) -> io::Result<()> {
    use std::os::unix::net::{UnixListener, UnixStream};

    // A dock already listening here keeps the socket: a second instance must not steal it.
    if UnixStream::connect(path).is_ok() {
        return Err(io::Error::new(
            io::ErrorKind::AddrInUse,
            format!("a dock is already listening at {}", path.display()),
        ));
    }
    if let Some(folder) = path.parent()
        && !folder.as_os_str().is_empty()
    {
        std::fs::create_dir_all(folder)?;
    }
    // Nothing is listening, so whatever file is at the path is a corpse; clear it before binding.
    if let Err(err) = std::fs::remove_file(path)
        && err.kind() != io::ErrorKind::NotFound
    {
        return Err(err);
    }
    let listener = UnixListener::bind(path)?;
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut line = String::new();
            if BufReader::new(&stream).read_line(&mut line).is_err() {
                continue;
            }
            let reply = match Command::from_name(line.trim()) {
                Some(Command::Show) => {
                    control.show();
                    if control.shown() { "shown" } else { "hidden" }
                }
                Some(Command::Hide) => {
                    control.hide();
                    if control.shown() { "shown" } else { "hidden" }
                }
                Some(Command::Toggle) => {
                    if control.toggle() { "shown" } else { "hidden" }
                }
                Some(Command::Status) => {
                    if control.shown() { "shown" } else { "hidden" }
                }
                None => "unknown",
            };
            if answer(&mut stream, reply).is_err() {
                // The client hung up before reading; the loop serves the next connection.
            }
        }
    });
    Ok(())
}

/// Writes `reply` and its newline to one connection. An error means the client went away before
/// reading its answer, which the loop drops rather than acting on.
#[cfg(unix)]
fn answer(stream: &mut std::os::unix::net::UnixStream, reply: &str) -> io::Result<()> {
    stream.write_all(reply.as_bytes())?;
    stream.write_all(b"\n")?;
    stream.flush()
}

/// A platform without unix sockets cannot serve one; the dock says so once and draws anyway.
#[cfg(not(unix))]
pub(crate) fn serve(_path: &Path, _control: Arc<dyn Control>) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "the control socket is unix only",
    ))
}

/// Start the socket for the running dock, logging once when it cannot be made.
pub(crate) fn start(control: Arc<dyn Control>) {
    let path = path();
    if !start_at(control, path) {}
}

/// [`start`] over an explicit path so tests can prove the missing-path branch without touching
/// the environment. Returns whether the socket bound.
pub(crate) fn start_at(control: Arc<dyn Control>, path: Option<PathBuf>) -> bool {
    let Some(path) = path else {
        eprintln!("omn-dock: no control socket: set $XDG_RUNTIME_DIR or $OMN_DOCK_SOCKET");
        return false;
    };
    if let Err(err) = serve(&path, control) {
        eprintln!("omn-dock: no control socket at {}: {err}", path.display());
        return false;
    }
    true
}

/// `omn-dock <command>`: sends one command to the dock that is listening and returns the exit
/// code — `0` when it answered, `1` when nothing was listening or there is no socket to reach, `2`
/// for a command that does not exist. A niri binding sees the code, so a shortcut that changes
/// nothing fails out loud instead of in silence.
pub(crate) fn client_mode(name: &str) -> i32 {
    command_exit(name, path().as_deref())
}

/// The client's exit path over an explicit socket path, so tests do not touch the environment.
fn command_exit(name: &str, path: Option<&Path>) -> i32 {
    let Some(command) = Command::from_name(name) else {
        eprintln!(
            "omn-dock: unknown command `{name}`; try one of {}",
            Command::NAMES.join(", ")
        );
        return 2;
    };
    let Some(path) = path else {
        eprintln!("omn-dock: no control socket: set $XDG_RUNTIME_DIR or $OMN_DOCK_SOCKET");
        return 1;
    };
    match client(path, command) {
        Ok(reply) => {
            println!("{reply}");
            0
        }
        Err(err) => {
            eprintln!("omn-dock: no dock listening at {}: {err}", path.display());
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;
    use crate::apps::Pin;
    use crate::dock::config::{AutoHide, Config};
    use crate::visibility::Link;

    static NEXT: AtomicU64 = AtomicU64::new(1);

    /// A socket path in the temporary folder, unique to the test and the process.
    fn temp_socket(name: &str) -> PathBuf {
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "omn-dock-{name}-{}-{serial}.sock",
            std::process::id()
        ))
    }

    /// A hub with one selected display and a pinned app, so its content rule is satisfied. It
    /// has no overlay handles and searches no `.desktop` directories: the tests drive the hub's
    /// aggregate state, not a compositor.
    fn test_hub(config: &Config) -> Arc<Hub> {
        let catalog = crate::apps::running::Catalog::new(
            Vec::new(),
            crate::apps::icons::Roots {
                data_home: None,
                data_dirs: Vec::new(),
                home: None,
                config_home: None,
                gsettings_theme: None,
            },
        );
        Hub::with_catalog(
            Vec::new(),
            Vec::new(),
            vec![Some("DP-1".to_owned())],
            config.clone(),
            catalog,
        )
    }

    fn pinned_config(auto_hide: AutoHide) -> Config {
        Config {
            pinned: vec![Pin {
                id: "fixture-a".to_owned(),
                cmd: None,
            }],
            auto_hide,
            ..Config::default()
        }
    }

    fn start_control(hub: &Arc<Hub>, path: &Path) {
        let control: Arc<dyn Control> = hub.clone();
        serve(path, control).expect("the socket binds");
    }

    #[test]
    fn every_command_reads_back_from_its_name() {
        for command in [
            Command::Show,
            Command::Hide,
            Command::Toggle,
            Command::Status,
        ] {
            assert_eq!(Command::from_name(command.name()), Some(command));
        }
        assert_eq!(Command::from_name("hola"), None);
        assert_eq!(Command::from_name(""), None);
    }

    #[test]
    fn the_socket_sits_in_the_runtime_folder() {
        let runtime = OsStr::new("/run/user/1000");
        let path = path_from(None, Some(runtime)).expect("a runtime folder");
        assert!(path.ends_with("omn-dock.sock"), "{}", path.display());
        assert_eq!(
            path_from(Some(OsStr::new("/tmp/x.sock")), Some(runtime)),
            Some(PathBuf::from("/tmp/x.sock"))
        );
    }

    #[test]
    fn without_a_runtime_folder_there_is_no_socket() {
        assert_eq!(path_from(None, None), None);
        assert_eq!(path_from(Some(OsStr::new("")), None), None);
    }

    #[test]
    fn missing_socket_path_logs_and_reports_failure_without_stopping_the_dock() {
        let hub = test_hub(&pinned_config(AutoHide::default()));
        let control: Arc<dyn Control> = hub;
        assert!(!start_at(control, None));
    }

    #[test]
    fn a_client_with_no_dock_exits_one() {
        let path = temp_socket("no-dock");
        assert_eq!(command_exit("status", Some(&path)), 1);
        assert_eq!(command_exit("status", None), 1);
    }

    #[test]
    fn an_unknown_command_exits_two_before_connecting() {
        assert_eq!(command_exit("hola", None), 2);
        let path = temp_socket("unknown-client");
        assert_eq!(command_exit("hola", Some(&path)), 2);
    }

    #[test]
    fn status_hide_show_and_toggle_drive_the_hub_aggregate() {
        let path = temp_socket("commands");
        let hub = test_hub(&pinned_config(AutoHide {
            enabled: true,
            delay: 0.5,
        }));
        start_control(&hub, &path);

        assert_eq!(client(&path, Command::Status).unwrap(), "shown");
        assert_eq!(client(&path, Command::Hide).unwrap(), "hidden");
        assert!(!hub.shown());
        assert_eq!(client(&path, Command::Status).unwrap(), "hidden");
        assert_eq!(client(&path, Command::Show).unwrap(), "shown");
        assert!(hub.shown());

        // Let auto-hide expire, then toggle shows it again and the next toggle hides it.
        assert!(!Link::poll_display(&*hub, 0, 0.0).changed);
        assert!(Link::poll_display(&*hub, 0, 0.5).auto_hidden);
        assert!(!hub.shown());
        assert_eq!(client(&path, Command::Toggle).unwrap(), "shown");
        assert!(hub.shown());
        assert_eq!(client(&path, Command::Toggle).unwrap(), "hidden");
        assert!(!hub.shown());
        assert_eq!(client(&path, Command::Toggle).unwrap(), "shown");
        assert!(hub.shown());
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn show_reports_hidden_when_no_selected_display_has_content() {
        let path = temp_socket("empty");
        let hub = test_hub(&Config::default());
        assert!(!hub.shown());
        start_control(&hub, &path);
        assert_eq!(client(&path, Command::Status).unwrap(), "hidden");
        assert_eq!(client(&path, Command::Show).unwrap(), "hidden");
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_stale_socket_file_is_taken_over() {
        let path = temp_socket("stale");
        let hub = test_hub(&pinned_config(AutoHide::default()));
        std::fs::write(&path, b"").expect("a stale file");
        start_control(&hub, &path);
        assert_eq!(client(&path, Command::Status).unwrap(), "shown");
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_live_dock_keeps_its_socket() {
        let path = temp_socket("taken");
        let hub = test_hub(&pinned_config(AutoHide::default()));
        start_control(&hub, &path);
        let control: Arc<dyn Control> = hub.clone();
        let err = serve(&path, control).expect_err("a second dock refuses");
        assert!(err.to_string().contains("listening"), "{err}");
        assert_eq!(client(&path, Command::Status).unwrap(), "shown");
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn an_unknown_line_answers_and_changes_nothing() {
        use std::io::{BufRead, BufReader, Write};

        let path = temp_socket("unknown");
        let hub = test_hub(&pinned_config(AutoHide::default()));
        start_control(&hub, &path);

        let mut stream = std::os::unix::net::UnixStream::connect(&path).expect("connect");
        stream.write_all(b"hola\n").expect("write");
        let mut reply = String::new();
        BufReader::new(stream).read_line(&mut reply).expect("read");
        assert_eq!(reply.trim(), "unknown");
        assert!(hub.shown());
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_client_that_hangs_up_does_not_stop_the_loop() {
        let path = temp_socket("hangup");
        let hub = test_hub(&pinned_config(AutoHide::default()));
        start_control(&hub, &path);
        std::os::unix::net::UnixStream::connect(&path).expect("connect");
        assert_eq!(client(&path, Command::Status).unwrap(), "shown");
        std::fs::remove_file(&path).ok();
    }
}
