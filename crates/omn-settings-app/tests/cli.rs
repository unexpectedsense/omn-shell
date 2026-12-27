use std::process::Command;

const NAME: &str = env!("CARGO_PKG_NAME");
const VERSION: &str = env!("CARGO_PKG_VERSION");
const BIN: &str = env!("CARGO_BIN_EXE_omn-settings-app");

fn run(arg: &str) -> std::process::Output {
    Command::new(BIN)
        .arg(arg)
        .output()
        .expect("run omn-settings-app")
}

#[test]
fn help_aliases_print_usage_and_exit_zero() {
    for alias in ["--help", "-h", "help"] {
        let output = run(alias);
        assert!(output.status.success(), "{alias}: {:?}", output.status);
        assert!(
            output.stderr.is_empty(),
            "{alias}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8(output.stdout).expect("utf-8 help");
        assert!(
            stdout.starts_with(&format!("{NAME} {VERSION}\n")),
            "{stdout}"
        );
        assert!(stdout.contains("Usage:"), "{stdout}");
        assert!(stdout.contains("--version"), "{stdout}");
        assert!(stdout.contains("focus"), "{stdout}");
    }
}

#[test]
fn version_aliases_print_the_package_version_and_exit_zero() {
    for alias in ["--version", "-v", "version"] {
        let output = run(alias);
        assert!(output.status.success(), "{alias}: {:?}", output.status);
        assert!(output.stderr.is_empty(), "{alias}: stderr not empty");
        let stdout = String::from_utf8(output.stdout).expect("utf-8 version");
        assert_eq!(stdout, format!("{NAME} {VERSION}\n"), "{alias}");
    }
}
