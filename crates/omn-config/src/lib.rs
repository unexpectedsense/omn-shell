//! Shared configuration pieces: surgical JSONC editing, canonical default texts, monitor
//! selection and language catalog metadata.
//!
//! This crate sits below the bar, dock and settings binaries. It is pure: no component imports,
//! no clock and no UI. Callers own their file paths and threading; the helpers here only edit
//! text, parse values and write atomically.

pub mod bluetooth;
pub mod cli;
pub mod defaults;
pub mod edit;
pub mod effects;
pub mod files;
pub mod lang;
pub mod monitors;
pub mod profiles;

pub use bluetooth::{
    BluetoothSettings, DEFAULT_DOWNLOADS_DIR, DEFAULT_OPENER, parse_bluetooth, parse_command,
    resolve_downloads_dir, validate_downloads_dir, validate_opener,
};
pub use edit::set_path;
pub use effects::{
    EffectMode, Effects, SurfaceEffects, legacy_mode, parse_effects, parse_surface,
};
pub use files::{read_or_default, write_atomic};
pub use monitors::{Mode, Monitors};
pub use profiles::{EffectProfile, ProfileError, ProfileStore};
