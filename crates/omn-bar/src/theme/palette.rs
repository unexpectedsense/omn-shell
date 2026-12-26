//! The bar's palette: `~/.config/omynix/apps/omn-bar/colors.jsonc`, or `$OMN_BAR_COLORS`.
//!
//! The loader, the keys and the resolution into the colours a view draws with live in
//! `omn-theme::palette`; this module names the bar's folder and environment variable, so every
//! call site keeps reading `palette::read()` instead of repeating them.

use std::path::PathBuf;

pub(crate) use omn_theme::palette::{Colors, Palette, stamp};

/// The bar's folder under `apps/`, and the variable that overrides the whole path.
const APP: &str = "omn-bar";
const ENV: &str = "OMN_BAR_COLORS";

/// The palette's path: `$OMN_BAR_COLORS`, else `~/.config/omynix/apps/omn-bar/colors.jsonc`.
pub(crate) fn path() -> Option<PathBuf> {
    omn_theme::palette::path(APP, ENV)
}

/// Reads the palette at start-up, writing the default file first when there is none.
pub(crate) fn load() -> (Palette, Vec<String>) {
    omn_theme::palette::load(APP, ENV)
}

/// Reads the palette, without writing anything. A missing file is `NotFound`, so the caller
/// decides whether that means "write the defaults" (start-up) or "use the theme's colours"
/// (the watcher, which never recreates a file the user removed).
pub(crate) fn read() -> std::io::Result<(Palette, Vec<String>)> {
    omn_theme::palette::read(APP, ENV)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_path_sits_under_the_bar() {
        let path = path().expect("a config folder");
        assert!(
            path.ends_with("omynix/apps/omn-bar/colors.jsonc"),
            "{}",
            path.display()
        );
    }
}
