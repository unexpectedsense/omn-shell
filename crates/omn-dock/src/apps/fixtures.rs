//! The invented apps the dock's scenes and render tests draw.
//!
//! Eight apps cycle in order, each with its own embedded SVG, so a captured frame is the same on
//! every machine: no real `.desktop` file is read and no system font is involved.

use std::sync::Arc;

use super::{Entry, IconSource};

/// `n` entries, cycling the eight fixture apps.
pub(crate) fn apps(n: usize) -> Arc<Vec<Entry>> {
    Arc::new((0..n).map(entry).collect())
}

fn entry(index: usize) -> Entry {
    let index = index % 8;
    let letter = (b'a' + index as u8) as char;
    Entry {
        id: format!("fixture-{letter}"),
        name: format!("Fixture {}", letter.to_ascii_uppercase()),
        class: None,
        desktop: None,
        stem: Some(format!("fixture-{letter}")),
        icon_name: None,
        exec: None,
        cmd: None,
        pin_id: format!("fixture-{letter}"),
        pin_cmd: None,
        pinned: true,
        icon: IconSource::Fixture(icon(index)),
    }
}

fn icon(index: usize) -> &'static [u8] {
    match index {
        0 => include_bytes!("../../tests/fixtures/icons/fixture-0.svg"),
        1 => include_bytes!("../../tests/fixtures/icons/fixture-1.svg"),
        2 => include_bytes!("../../tests/fixtures/icons/fixture-2.svg"),
        3 => include_bytes!("../../tests/fixtures/icons/fixture-3.svg"),
        4 => include_bytes!("../../tests/fixtures/icons/fixture-4.svg"),
        5 => include_bytes!("../../tests/fixtures/icons/fixture-5.svg"),
        6 => include_bytes!("../../tests/fixtures/icons/fixture-6.svg"),
        _ => include_bytes!("../../tests/fixtures/icons/fixture-7.svg"),
    }
}
