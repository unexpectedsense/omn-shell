//! The suite's theme: the JSONC reader, the palette file and the colour type.
//!
//! Both components read their configuration with [`jsonc::normalize`] and colour with
//! `rune::Color`, re-exported here so a component imports its theme from one place instead of
//! reaching into the bar's binary crate. [`palette`] owns one component's palette file and the
//! resolution from it to the colours a view draws with; the bar is its only user today, and a
//! second component's keys arrive as its own config does.

pub mod jsonc;
pub mod palette;

pub use rune::{Color, oklcha};
