//! The shared metadata flags every binary answers before it starts its normal work.

use std::ffi::OsString;

/// What the first command-line argument asks the binary to print.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meta {
    Help,
    Version,
}

/// Recognize the help and version aliases only in the first argument, leaving commands such as
/// `show` or `focus` untouched.
pub fn meta(args: &[OsString]) -> Option<Meta> {
    match args.first()?.to_str()? {
        "help" | "-h" | "--help" => Some(Meta::Help),
        "version" | "-v" | "--version" => Some(Meta::Version),
        _ => None,
    }
}

/// Build the help page: the package header, a one-line description, the binary's own usage and
/// commands, and every Rune tooling flag this build accepts (excluding `--help`, which the binary
/// owns).
pub fn render_help(name: &str, version: &str, about: &str, body: &str) -> String {
    let mut out = format!("{name} {version}\n{about}\n\n{body}");
    if !out.ends_with('\n') {
        out.push('\n');
    }

    let flags: Vec<_> = rune::tooling::flags()
        .iter()
        .filter(|flag| flag.name != "--help")
        .collect();
    if flags.is_empty() {
        return out;
    }

    let usages: Vec<String> = flags.iter().map(|flag| flag_usage(flag)).collect();
    let width = usages.iter().map(String::len).max().unwrap_or(0);
    out.push_str("\nRune tooling options:\n");
    for (usage, flag) in usages.iter().zip(&flags) {
        out.push_str(&format!(
            "  {usage:<width$}  {}\n",
            flag.description,
            width = width
        ));
    }
    out
}

/// The `--flag VALUE` form of one Rune flag, with its short alias first when it has one.
fn flag_usage(flag: &rune::tooling::FlagSpec) -> String {
    let usage = match flag.value {
        rune::tooling::FlagValue::None => flag.name.to_owned(),
        rune::tooling::FlagValue::Required(value) => format!("{} {value}", flag.name),
        rune::tooling::FlagValue::Optional(value) => format!("{} [{value}]", flag.name),
        _ => flag.name.to_owned(),
    };
    match flag.short {
        Some(short) => format!("{short}, {usage}"),
        None => usage,
    }
}

/// Print the metadata output and return true when this process was invoked with one of the
/// aliases; the binaries call this before touching sockets, config or windows.
pub fn handle_meta(name: &str, version: &str, about: &str, body: &str) -> bool {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match meta(&args) {
        Some(Meta::Help) => {
            print!("{}", render_help(name, version, about, body));
            true
        }
        Some(Meta::Version) => {
            println!("{name} {version}");
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    fn args(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    #[test]
    fn help_and_version_aliases_are_recognized_as_the_first_argument() {
        for alias in ["--help", "-h", "help"] {
            assert_eq!(meta(&args(&[alias])), Some(Meta::Help), "{alias}");
        }
        for alias in ["--version", "-v", "version"] {
            assert_eq!(meta(&args(&[alias])), Some(Meta::Version), "{alias}");
        }
        for ordinary in [
            "show",
            "hide",
            "toggle",
            "status",
            "focus",
            "--migrate-ags",
            "--scene",
            "--snap",
        ] {
            assert_eq!(meta(&args(&[ordinary])), None, "{ordinary}");
        }
        assert_eq!(meta(&[]), None);
        assert_eq!(meta(&args(&["--help", "extra"])), Some(Meta::Help));
        assert_eq!(meta(&args(&["show", "--help"])), None);
    }

    #[test]
    fn the_help_page_has_the_header_body_and_available_rune_flags() {
        let help = render_help(
            "demo",
            "1.2.3",
            "A demo tool.",
            "Usage:\n  demo [OPTIONS]\n",
        );
        assert!(
            help.starts_with("demo 1.2.3\nA demo tool.\n\nUsage:\n  demo [OPTIONS]\n"),
            "{help}"
        );
        let flags = rune::tooling::flags();
        if !flags.is_empty() {
            assert!(help.contains("\nRune tooling options:\n"), "{help}");
            for flag in flags.iter().filter(|flag| flag.name != "--help") {
                assert!(
                    help.contains(flag.name),
                    "missing {} from {help}",
                    flag.name
                );
            }
        }
    }
}
