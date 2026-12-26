//! The shared look: the JSONC reader, the colour palette and the persisted settings.
//!
//! Every layer above reads these; none of them knows about the bar or its modules. The reader and
//! the palette live in the workspace's `omn-theme` crate; the modules here re-export them under
//! the bar's folder and defaults.

pub(crate) mod effects;
pub(crate) mod jsonc;
pub(crate) mod palette;
pub(crate) mod settings;
