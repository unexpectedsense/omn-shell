//! The layer rules shared by the dock and its foundation, checked against every source file.
//!
//! `runtime -> dock`: a file under `dock/` may use the crate root and anything below it, but it
//! may not reach into `runtime/`. And the dock is its own crate: nothing here may import
//! `omn-bar`. The shared theme is the base of both binaries, so it may not name either one.
//!
//! This is a coarse scan, not the tokenizer `crates/omn-bar/tests/architecture.rs` runs: it
//! strips comments and then looks for the three names in what is left. A string literal holding
//! one of them would be a false positive, and nothing in these crates does that today. The bar's
//! check stays the exact one for its own layers.

// A broken tree should fail the test loudly, as the bar's own layer check does.
#![allow(clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};

fn source_files(root: &Path, into: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(root).expect("a source directory") {
        let path = entry.expect("a directory entry").path();
        if path.is_dir() {
            source_files(&path, into);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            into.push(path);
        }
    }
}

/// `source` without its comments: line comments dropped and block comments removed, nested as
/// Rust allows them. Strings are left alone; see the module docs.
fn without_comments(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut rest = source.char_indices().peekable();
    let mut block_depth = 0usize;
    while let Some((_, c)) = rest.next() {
        if block_depth > 0 {
            if c == '/' && rest.peek().is_some_and(|(_, next)| *next == '*') {
                rest.next();
                block_depth += 1;
            } else if c == '*' && rest.peek().is_some_and(|(_, next)| *next == '/') {
                rest.next();
                block_depth -= 1;
            } else if c == '\n' {
                out.push('\n');
            }
            continue;
        }
        if c == '/' && rest.peek().is_some_and(|(_, next)| *next == '/') {
            while let Some((_, next)) = rest.peek() {
                if *next == '\n' {
                    break;
                }
                rest.next();
            }
            continue;
        }
        if c == '/' && rest.peek().is_some_and(|(_, next)| *next == '*') {
            rest.next();
            block_depth = 1;
            continue;
        }
        out.push(c);
    }
    out
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .expect("a path under src")
        .to_string_lossy()
        .replace('\\', "/")
}

fn violations(root: &Path) -> Vec<String> {
    let mut files = Vec::new();
    source_files(root, &mut files);
    let mut violations = Vec::new();
    for path in files {
        let rel = relative(root, &path);
        let source = fs::read_to_string(&path).expect("read a source file");
        let code = without_comments(&source);
        for (number, line) in code.lines().enumerate() {
            if line.contains("omn_bar") {
                violations.push(format!("src/{rel}:{}: imports omn-bar", number + 1));
            }
            if rel.starts_with("dock/") && line.contains("crate::runtime") {
                violations.push(format!(
                    "src/{rel}:{}: dock may not import runtime",
                    number + 1
                ));
            }
        }
    }
    violations
}

/// The component a line of a shared crate names, if any. Shared crates sit below all three
/// binaries, so even a type position or a `cfg` reference is upward.
fn component(line: &str) -> Option<&'static str> {
    if line.contains("omn_bar") {
        Some("omn-bar")
    } else if line.contains("omn_dock") {
        Some("omn-dock")
    } else if line.contains("omn_settings_app") {
        Some("omn-settings-app")
    } else {
        None
    }
}

fn component_violations(root: &Path, crate_name: &str) -> Vec<String> {
    let mut files = Vec::new();
    source_files(root, &mut files);
    let mut violations = Vec::new();
    for path in files {
        let rel = relative(root, &path);
        let source = fs::read_to_string(&path).expect("read a source file");
        for (number, line) in without_comments(&source).lines().enumerate() {
            if let Some(name) = component(line) {
                violations.push(format!(
                    "src/{rel}:{}: {crate_name} may not name {name}",
                    number + 1
                ));
            }
        }
    }
    violations
}

fn theme_violations(root: &Path) -> Vec<String> {
    component_violations(root, "omn-theme")
}

#[test]
fn the_layers_hold() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let violations = violations(&root);
    assert!(violations.is_empty(), "{violations:#?}");
}

#[test]
fn the_theme_stays_below_the_components() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../omn-theme/src");
    let violations = theme_violations(&root);
    assert!(violations.is_empty(), "{violations:#?}");
}

#[test]
fn the_shared_config_crate_stays_below_the_components() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../omn-config/src");
    let violations = component_violations(&root, "omn-config");
    assert!(violations.is_empty(), "{violations:#?}");
}

#[test]
fn detects_a_component_name_in_a_shared_crate() {
    let dir = std::env::temp_dir().join(format!("omn-config-layers-{}", std::process::id()));
    fs::create_dir_all(&dir).expect("create the fixture");
    let file = dir.join("lib.rs");
    fs::write(&file, "use omn_settings_app::App;\n").expect("write the fixture");
    let found = component_violations(&dir, "omn-config");
    fs::remove_dir_all(&dir).expect("clean the fixture");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("omn-config may not name omn-settings-app"),
        "{found:?}"
    );
}

#[test]
fn detects_a_runtime_import_from_the_dock() {
    let dir = std::env::temp_dir().join(format!("omn-dock-layers-{}", std::process::id()));
    let dock = dir.join("dock");
    fs::create_dir_all(&dock).expect("create the fixture");
    let file = dock.join("view.rs");
    fs::write(&file, "use crate::runtime::run;\n").expect("write the fixture");
    let found = violations(&dir);
    fs::remove_dir_all(&dir).expect("clean the fixture");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("dock may not import runtime"),
        "{found:?}"
    );
}

#[test]
fn detects_a_component_name_in_the_theme() {
    let dir = std::env::temp_dir().join(format!("omn-theme-layers-{}", std::process::id()));
    fs::create_dir_all(&dir).expect("create the fixture");
    let file = dir.join("palette.rs");
    fs::write(&file, "use omn_bar::palette::Palette;\n").expect("write the fixture");
    let found = theme_violations(&dir);
    fs::remove_dir_all(&dir).expect("clean the fixture");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("omn-theme may not name omn-bar"),
        "{found:?}"
    );
}
