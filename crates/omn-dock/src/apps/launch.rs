//! The `.desktop` `Exec` line, and the press that runs it.
//!
//! The Desktop Entry spec orders the work in three passes: the string escapes apply to the whole
//! value, the quoting rules then split that result into arguments, and only then are the field
//! codes expanded. Keeping the order is what makes a quoted `\t` stay a tab and a quoted `\$` stay
//! a dollar. `desktop.rs` keeps the raw value, so this module is the only unescaping pass.
//!
//! [`action`] then puts one press in the roadmap's order: the running window first, then the pin's
//! `cmd`, then the entry's `Exec` — the parsed arguments with the raw text as a fallback — and the
//! id last. [`Spawn`] hands the job to its own thread; no press waits for an app, and nothing here
//! runs on the UI thread.

use std::path::Path;
use std::process::{Command, Stdio};

use crate::apps::Entry;
use crate::wm::Window;

/// The arguments to run `exec` with, or `()` when the line cannot be followed exactly.
///
/// `name` fills `%c`, `icon` fills `%i` and `desktop` fills `%k`. A rejection is not fatal: the
/// caller falls back to running the raw `exec` through `sh -c`.
pub(crate) fn exec_argv(
    exec: &str,
    name: &str,
    icon: Option<&str>,
    desktop: &Path,
) -> Result<Vec<String>, ()> {
    let value = unescape_general(exec)?;
    let tokens = tokenise(&value)?;

    let mut argv = Vec::with_capacity(tokens.len());
    for token in &tokens {
        fields(token, name, icon, desktop, &mut argv)?;
    }
    if argv.is_empty() {
        return Err(());
    }
    Ok(argv)
}

/// The spec's string escapes, applied to the whole value whether it is quoted or not: `\\`, `\s`,
/// `\n`, `\t` and `\r`. Any other backslash, including a trailing one, leaves the line unusable.
fn unescape_general(value: &str) -> Result<String, ()> {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        out.push(match chars.next() {
            Some('\\') => '\\',
            Some('s') => ' ',
            Some('n') => '\n',
            Some('t') => '\t',
            Some('r') => '\r',
            _ => return Err(()),
        });
    }
    Ok(out)
}

/// Split the unescaped value on unquoted spaces, with `"` toggling the quoting.
///
/// Inside the quotes `\"`, `` \` ``, `\$` and `\\` stand for the character itself; any other
/// backslash is literal, because the general pass has already consumed the escapes it owns and
/// left `\t`-style leftovers that belong to the argument. Nothing else quotes: an apostrophe is an
/// ordinary character, so `it's` keeps its own. An unclosed quote is an error, and an empty
/// argument (`""`) is dropped.
fn tokenise(value: &str) -> Result<Vec<String>, ()> {
    let mut tokens = Vec::new();
    let mut token = String::new();
    let mut quoted = false;
    let mut chars = value.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            ' ' if !quoted => {
                if !token.is_empty() {
                    tokens.push(std::mem::take(&mut token));
                }
            }
            '"' => quoted = !quoted,
            '\\' if quoted => match chars.next_if(|next| matches!(next, '"' | '`' | '$' | '\\')) {
                Some(escaped) => token.push(escaped),
                None => token.push('\\'),
            },
            _ => token.push(c),
        }
    }
    if quoted {
        return Err(());
    }
    if !token.is_empty() {
        tokens.push(token);
    }
    Ok(tokens)
}

/// Expand one token's field codes into `argv`, in a single left-to-right walk.
///
/// `%i` is the only code that yields two arguments, so the spec's "on their own" rule is kept for
/// it alone: a token that is exactly `%i` becomes `--icon <icon>` (or nothing), and `%i` inside a
/// longer token rejects the line. The file and URL codes are simply dropped. A token left empty is
/// dropped, and appended text is never rescanned, so `%%f` is a literal `%f`.
fn fields(
    token: &str,
    name: &str,
    icon: Option<&str>,
    desktop: &Path,
    argv: &mut Vec<String>,
) -> Result<(), ()> {
    if token == "%i" {
        if let Some(icon) = icon.filter(|icon| !icon.is_empty()) {
            argv.push("--icon".to_owned());
            argv.push(icon.to_owned());
        }
        return Ok(());
    }

    let mut expanded = String::with_capacity(token.len());
    let mut chars = token.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            expanded.push(c);
            continue;
        }
        match chars.next().ok_or(())? {
            '%' => expanded.push('%'),
            'f' | 'F' | 'u' | 'U' | 'd' | 'D' | 'n' | 'N' | 'v' | 'm' => {}
            'c' => expanded.push_str(name),
            // A path that is not UTF-8 has no argument form. Rejecting the line hands the whole
            // `Exec` to `sh -c` in the fallback, which is deliberate: dropping `%k` would launch
            // the app with the wrong arguments.
            'k' => expanded.push_str(desktop.to_str().ok_or(())?),
            // Only a token that is exactly `%i` may produce the two icon arguments.
            'i' => return Err(()),
            _ => return Err(()),
        }
    }
    if !expanded.is_empty() {
        argv.push(expanded);
    }
    Ok(())
}

/// The command the dock's separator and message launch to reach the settings window.
pub(crate) const SETTINGS_COMMAND: &str = "omn-settings-app";

/// The settings window's compositor app id. It stays `omn-settings` so existing compositor
/// rules and desktop data paths keep matching after the crate/binary rename.
pub(crate) const SETTINGS_APP_ID: &str = "omn-settings";

/// Whether `window` is the shared settings window; the dock represents it with the cog icon's
/// running dot instead of adding a separate unpinned item.
pub(crate) fn is_settings_window(window: &Window) -> bool {
    let app_id = crate::apps::normalise(&window.app_id);
    !app_id.is_empty() && app_id == crate::apps::normalise(SETTINGS_APP_ID)
}

/// The settings launcher action, off the UI thread through the existing launcher.
pub(crate) fn settings_action() -> Action {
    Action::Shell(SETTINGS_COMMAND.to_owned())
}

/// What a press on an entry asks for, in the roadmap's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// Focus the running window with this compositor id.
    Focus(String),
    /// Start `argv` directly; if it cannot start, run `fallback` through `sh -c`.
    Run { argv: Vec<String>, fallback: String },
    /// Run the text through a POSIX `sh -c`: a `cmd` override, an `Exec` the parser rejected, or
    /// the id of an entry whose file is gone.
    Shell(String),
    /// Nothing was ever installed under the entry's id.
    Nothing,
}

/// The part of an [`Action`] a launcher can carry out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Job {
    Run { argv: Vec<String>, fallback: String },
    Shell(String),
}

/// Where the dock hands a launch: the real one starts a thread, the tests record the job.
pub(crate) trait Launcher: Send + Sync {
    /// Take `job`, reporting whether the launcher accepted it — never whether the app started.
    fn submit(&self, job: Job) -> bool;
}

/// The production launcher: one named thread per job, so a press returns at once.
pub(crate) struct Spawn;

impl Launcher for Spawn {
    fn submit(&self, job: Job) -> bool {
        std::thread::Builder::new()
            .name("omn-dock-launch".to_owned())
            .spawn(move || launch(job))
            .is_ok()
    }
}

/// Carry out one job on the launch thread. `home` is resolved here, not in `submit`: it reads the
/// environment, and the press path should touch nothing at all. The thread waits for the child so
/// a launcher that does not fork is reaped; the child keeps running if the dock exits.
// Reached only through `Spawn::submit`; no test may start a process.
fn launch(job: Job) {
    let home = rune::dirs::home();
    let home = home.as_deref();
    match job {
        Job::Shell(command) => shell(&command, home),
        Job::Run { mut argv, fallback } => {
            expand_tilde(&mut argv, home);
            let started = direct(&argv).is_some_and(|(program, args)| {
                let mut command = Command::new(program);
                command.args(args);
                run(&mut command, home).is_ok()
            });
            if !started {
                shell(&fallback, home);
            }
        }
    }
}

/// Expand a leading `~` or `~/` in each argument to `home`, as a shell does for an unquoted word.
/// The Desktop Entry spec does not expand tildes in `Exec`, but hand-written entries commonly use
/// them; without this the program receives a literal `~/...` and fails to find the file.
fn expand_tilde(argv: &mut [String], home: Option<&Path>) {
    let Some(home) = home.and_then(Path::to_str) else {
        return;
    };
    for arg in argv {
        if arg == "~" {
            *arg = home.to_owned();
        } else if let Some(rest) = arg.strip_prefix("~/") {
            *arg = format!("{home}/{rest}");
        }
    }
}

/// Run `command` from home, with no stdio, and wait for it. The error is only a failure to start
/// or wait, which is what makes the shell fallback worth trying; a non-zero exit is not one.
// The launch thread is the only caller.
fn run(command: &mut Command, home: Option<&Path>) -> std::io::Result<()> {
    if let Some(home) = home {
        command.current_dir(home);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(drop)
}

/// Run `command` through a POSIX `sh -c`, waiting for it. A shell that cannot start at all is the
/// only failure worth a line: the app's own output is dropped, and its exit code is its own.
// Reached only through the launch thread.
fn shell(command: &str, home: Option<&Path>) {
    let mut sh = Command::new("sh");
    sh.arg("-c").arg(command);
    if let Err(error) = run(&mut sh, home) {
        eprintln!("omn-dock: could not run `sh -c {command}`: {error}");
    }
}

/// The program and arguments of a [`Job::Run`], or `None` when there is no program to start and
/// the fallback must stand in. The parser rejects an empty `Exec`, but a `Job` can be built by
/// hand, so a bare or empty `argv` takes the shell path instead of a panic on `argv[0]`.
// Reached only through the launch thread.
fn direct(argv: &[String]) -> Option<(&str, &[String])> {
    let (program, args) = argv.split_first()?;
    (!program.is_empty()).then_some((program.as_str(), args))
}

/// What a press on `entry` asks for: the first matching window, then the pin's `cmd`, then the
/// `.desktop` `Exec`, then the id.
///
/// Focus comes first so a press never opens a second instance. A `cmd` is the user's override and
/// beats the file. `Exec` travels as both its parsed arguments and its raw text, so the launcher
/// can start the program directly and fall back to a shell only when it cannot start at all. The
/// id is the last resort for an entry whose `.desktop` file disappeared; an entry with nothing at
/// all is `Nothing` rather than a shell that would only fail.
pub(crate) fn action(entry: &Entry, windows: &[Window]) -> Action {
    if let Some(window) = windows.iter().find(|window| entry.matches(window)) {
        return Action::Focus(window.id.clone());
    }
    if let Some(cmd) = entry.cmd.as_deref() {
        return Action::Shell(cmd.to_owned());
    }
    if let Some(exec) = entry.exec.as_deref() {
        let desktop = entry.desktop.as_deref().unwrap_or(Path::new(""));
        return match exec_argv(exec, &entry.name, entry.icon_name.as_deref(), desktop) {
            Ok(argv) => Action::Run {
                argv,
                fallback: exec.to_owned(),
            },
            Err(()) => Action::Shell(exec.to_owned()),
        };
    }
    if !entry.id.is_empty() {
        return Action::Shell(entry.id.clone());
    }
    Action::Nothing
}

/// The test launcher: records what would have run and never starts a process.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct Fake {
    jobs: std::sync::Mutex<Vec<Job>>,
}

#[cfg(test)]
impl Fake {
    pub(crate) fn jobs(&self) -> Vec<Job> {
        self.jobs.lock().expect("the fake's job list").clone()
    }
}

#[cfg(test)]
impl Launcher for Fake {
    fn submit(&self, job: Job) -> bool {
        self.jobs.lock().expect("the fake's job list").push(job);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn argv(exec: &str, name: &str, icon: Option<&str>) -> Result<Vec<String>, ()> {
        exec_argv(exec, name, icon, Path::new("/apps/fixture.desktop"))
    }

    fn entry(exec: Option<&str>, cmd: Option<&str>, id: &str) -> Entry {
        entry_with(exec, cmd, id, None)
    }

    fn entry_with_desktop(exec: &str, desktop: &str) -> Entry {
        entry_with(
            Some(exec),
            None,
            "org.example.Fixture",
            Some(Path::new(desktop)),
        )
    }

    fn entry_with(
        exec: Option<&str>,
        cmd: Option<&str>,
        id: &str,
        desktop: Option<&Path>,
    ) -> Entry {
        Entry {
            id: id.to_owned(),
            name: "Fixture".to_owned(),
            class: None,
            desktop: desktop.map(Path::to_path_buf),
            stem: Some(id.to_owned()),
            icon_name: Some("fixture-icon".to_owned()),
            exec: exec.map(str::to_owned),
            cmd: cmd.map(str::to_owned),
            pin_id: id.to_owned(),
            pin_cmd: cmd.map(str::to_owned),
            pinned: true,
            icon: crate::apps::IconSource::Missing,
        }
    }

    fn window(id: &str, app_id: &str) -> Window {
        Window {
            id: id.to_owned(),
            app_id: app_id.to_owned(),
            title: "Invented".to_owned(),
            focused: false,
            urgent: false,
            output: None,
        }
    }

    #[test]
    fn plain_arguments_and_double_quotes_tokenise() {
        assert_eq!(
            argv("fixture --new", "Fixture", None).unwrap(),
            ["fixture", "--new"]
        );
        assert_eq!(
            argv("fixture \"a b\"", "Fixture", None).unwrap(),
            ["fixture", "a b"]
        );
        assert_eq!(argv("fixture \"\"", "Fixture", None).unwrap(), ["fixture"]);
        // A single quote is not one of the spec's quotes, so an apostrophe stays literal.
        assert_eq!(
            argv("fixture it's", "Fixture", None).unwrap(),
            ["fixture", "it's"]
        );
    }

    #[test]
    fn the_general_escapes_run_before_tokenising() {
        // `\s` is a space by the time the arguments split, so it separates `C:\tmp` and `dir`.
        assert_eq!(
            argv(r#"fixture C:\\tmp\sdir"#, "Fixture", None).unwrap(),
            ["fixture", "C:\\tmp", "dir"]
        );
        // Quoting happens after that pass, so a quoted `\t` is a tab inside one argument.
        assert_eq!(
            argv(r#"fixture "a\tb""#, "Fixture", None).unwrap(),
            ["fixture", "a\tb"]
        );
    }

    #[test]
    fn field_codes_expand_or_are_removed() {
        assert_eq!(argv("fixture %f %U", "Fixture", None).unwrap(), ["fixture"]);
        assert_eq!(
            argv("fixture %i", "Fixture", Some("fixture-icon")).unwrap(),
            ["fixture", "--icon", "fixture-icon"]
        );
        assert_eq!(argv("fixture %i", "Fixture", None).unwrap(), ["fixture"]);
        assert_eq!(
            argv("fixture %c %k", "Fixture App", None).unwrap(),
            ["fixture", "Fixture App", "/apps/fixture.desktop"]
        );
        assert_eq!(
            argv("fixture %d %D %n %N %v %m", "Fixture", None).unwrap(),
            ["fixture"]
        );
        assert_eq!(
            argv("fixture 100%%", "Fixture", None).unwrap(),
            ["fixture", "100%"]
        );
        assert_eq!(
            argv("fixture %%f", "Fixture", None).unwrap(),
            ["fixture", "%f"],
            "expanded once"
        );
    }

    #[test]
    fn an_unknown_code_or_an_empty_command_rejects_the_exec() {
        assert!(argv("fixture %z", "Fixture", None).is_err());
        assert!(argv("fixture %", "Fixture", None).is_err());
        assert!(argv("", "Fixture", None).is_err());
        assert!(argv("   ", "Fixture", None).is_err());
    }

    #[test]
    fn a_quoted_dollar_keeps_the_literal_dollar() {
        // The value holds `"\\$HOME"`; the general pass makes it `"\$HOME"`, then quoting makes
        // the argument `$HOME`.
        assert_eq!(
            argv(r#"fixture "\\$HOME""#, "Fixture", None).unwrap(),
            ["fixture", "$HOME"]
        );
        // A single `\$` is not one of the five string escapes, so the Exec is rejected and the
        // launch falls back to `sh -c`.
        assert!(argv(r#"fixture "\$HOME""#, "Fixture", None).is_err());
    }

    #[test]
    fn a_quoted_backslash_stays_literal_and_an_unclosed_quote_rejects_the_exec() {
        // The general pass leaves the `\t` of `C:\tmp`, and inside the quotes only the quoted
        // escapes are special, so the leftover backslash is kept.
        assert_eq!(
            argv(r#"fixture "C:\\tmp""#, "Fixture", None).unwrap(),
            ["fixture", "C:\\tmp"]
        );
        assert!(
            argv(r#"fixture "a b"#, "Fixture", None).is_err(),
            "an unclosed quote"
        );
        // A single quote is an ordinary character: it neither groups nor escapes.
        assert_eq!(
            argv("fixture 'a b'", "Fixture", None).unwrap(),
            ["fixture", "'a", "b'"]
        );
    }

    #[test]
    fn the_other_general_backslashes_reject_the_exec() {
        // `\"` and a backslash at end of line are outside the five escapes.
        assert!(argv(r#"fixture "a\"b""#, "Fixture", None).is_err());
        assert!(argv(r#"fixture a\"#, "Fixture", None).is_err());
    }

    #[test]
    fn a_code_inside_a_longer_token_follows_the_same_rules() {
        // A dropped code leaves its neighbours joined, and a trailing `%` rejects the line.
        assert_eq!(
            argv("fixture a%fb", "Fixture", None).unwrap(),
            ["fixture", "ab"]
        );
        assert!(argv("fixture 50%", "Fixture", None).is_err());
        // `%i` is the only code whose two arguments cannot sit inside a longer token.
        assert!(argv("fixture x%i", "Fixture", Some("fixture-icon")).is_err());
        assert_eq!(
            argv("fixture %i x", "Fixture", Some("fixture-icon")).unwrap(),
            ["fixture", "--icon", "fixture-icon", "x"]
        );
    }

    #[test]
    fn an_empty_icon_or_path_contributes_nothing() {
        assert_eq!(
            argv("fixture %i", "Fixture", Some("")).unwrap(),
            ["fixture"]
        );
        assert_eq!(
            exec_argv("fixture %k", "Fixture", None, Path::new("")).unwrap(),
            ["fixture"]
        );
    }

    #[test]
    fn focus_beats_a_cmd_which_beats_the_exec_which_beats_the_id() {
        let windows = [window("1", "localsend")];
        let e = entry(Some("fixture --new"), Some("fixture --cmd"), "LocalSend");
        assert_eq!(action(&e, &windows), Action::Focus("1".to_owned()));

        let e = entry(Some("fixture --new"), Some("fixture --cmd"), "LocalSend");
        assert_eq!(action(&e, &[]), Action::Shell("fixture --cmd".to_owned()));
    }

    #[test]
    fn the_exec_runs_directly_and_falls_back_to_its_shell_text() {
        let e = entry_with_desktop("fixture --new", "/apps/fixture.desktop");
        let Action::Run { argv, fallback } = action(&e, &[]) else {
            panic!("not a run")
        };
        assert_eq!(argv, ["fixture", "--new"]);
        assert_eq!(fallback, "fixture --new");
    }

    #[test]
    fn an_exec_without_a_desktop_expands_the_path_code_to_nothing() {
        let e = entry(Some("fixture %k"), None, "org.example.Fixture");
        assert_eq!(
            action(&e, &[]),
            Action::Run {
                argv: vec!["fixture".to_owned()],
                fallback: "fixture %k".to_owned(),
            }
        );
    }

    #[test]
    fn an_unparsable_exec_is_the_shell_fallback() {
        let e = entry_with_desktop("fixture %z", "/apps/fixture.desktop");
        assert_eq!(action(&e, &[]), Action::Shell("fixture %z".to_owned()));
    }

    #[test]
    fn an_entry_with_no_data_but_an_id_is_a_shell_of_the_id() {
        let e = entry(None, None, "org.example.Gone");
        assert_eq!(
            action(&e, &[]),
            Action::Shell("org.example.Gone".to_owned())
        );
    }

    #[test]
    fn an_entry_with_no_data_at_all_is_nothing() {
        let e = entry(None, None, "");
        assert_eq!(action(&e, &[]), Action::Nothing);
    }

    #[test]
    fn a_run_without_a_program_falls_back_instead_of_indexing() {
        let argv = ["fixture".to_owned(), "--new".to_owned()];
        assert_eq!(
            direct(&argv).map(|(program, args)| (program, args.len())),
            Some(("fixture", 1))
        );
        assert_eq!(direct(&[]), None, "an empty argv has no program");
        assert_eq!(
            direct(&[String::new(), "--new".to_owned()]),
            None,
            "an empty program has none either"
        );
    }

    #[test]
    fn a_leading_tilde_is_expanded_for_direct_launches() {
        let mut args = vec![
            "appimage-run".to_owned(),
            "~/AppImages/opencode.AppImage".to_owned(),
            "~".to_owned(),
            "~other/keep".to_owned(),
            "literal/~/keep".to_owned(),
        ];
        expand_tilde(&mut args, Some(Path::new("/home/person")));
        assert_eq!(
            args,
            [
                "appimage-run",
                "/home/person/AppImages/opencode.AppImage",
                "/home/person",
                "~other/keep",
                "literal/~/keep",
            ]
        );

        let mut unchanged = vec!["~/keep".to_owned()];
        expand_tilde(&mut unchanged, None);
        assert_eq!(unchanged, ["~/keep"]);
    }

    #[test]
    fn the_fake_launcher_records_queued_jobs_and_starts_nothing() {
        let fake = Fake::default();
        assert!(fake.submit(Job::Shell("fixture".to_owned())));
        assert_eq!(fake.jobs(), vec![Job::Shell("fixture".to_owned())]);
    }
}
