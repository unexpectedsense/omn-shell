//! The window-manager layer: the neutral record, the event, and the backend trait.
//!
//! The dock only needs the compositor's open windows. Each backend normalises what it has into
//! [`Window`], pushes a payload-free [`WmEvent`] when the set changes, and exposes focus and close
//! by the opaque id string the compositor gave. Nothing here reads the environment or spawns a
//! process; the detector and the niri backend are their own modules.

// The layer is wired into the runtime by Task 7 of the step-3 plan; until then its items have no
// production caller. Remove this allow when the runtime task lands.
#![allow(dead_code)]

use std::sync::Arc;

mod detect;
#[cfg(test)]
mod fake;
mod niri;
mod no_wm;

#[cfg(test)]
pub(crate) use fake::Fake;
pub(crate) use niri::Niri;
pub(crate) use no_wm::NoWm;

/// One open window, normalised across compositors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Window {
    /// The compositor's handle for focus and close: a niri id, a Mango id or a Hyprland `0x…`
    /// address. Compared as a string and never parsed back.
    pub(crate) id: String,
    /// The compositor's app identifier; empty when it did not report one.
    pub(crate) app_id: String,
    /// The window title; empty when it did not report one.
    pub(crate) title: String,
    /// The window has the compositor's focus.
    pub(crate) focused: bool,
    /// The window asked for attention.
    pub(crate) urgent: bool,
    /// The output the window's workspace lives on, when the backend can name it.
    pub(crate) output: Option<String>,
}

/// What changed, with no payload: the backend keeps its cache and the caller re-reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WmEvent {
    Opened,
    Closed,
    Focused,
    Urgency(bool),
    /// The whole set may have changed, from a new snapshot or a reset. There is no finer event.
    Snapshot,
}

/// The compositor seam. Every call is cheap: `windows` reads a cache, and the actions hand a
/// command to a thread instead of waiting for the compositor.
pub(crate) trait Wm: Send + Sync {
    fn windows(&self) -> Vec<Window>;
    fn focus(&self, id: &str) -> bool;
    fn close(&self, id: &str) -> bool;
    fn subscribe(&self, on_event: Box<dyn Fn(WmEvent) + Send>);
}

/// Whether the dock starts the window-manager layer. A scene pins its own state and a headless
/// run has no session, so neither may detect a compositor or spawn a child.
pub(crate) fn starts(headless: bool, args: impl IntoIterator<Item = String>) -> bool {
    !headless && !args.into_iter().any(|arg| arg == "--scene")
}

/// What the detector picked. The dock holds `wm`; `niri` is the concrete backend when the
/// runtime needs to name it for the follow callback.
pub(crate) struct Selection {
    pub(crate) wm: Arc<dyn Wm>,
    pub(crate) niri: Option<Arc<Niri>>,
}

impl detect::Detected {
    /// The backend for this session, plus warnings to print once. Mango and Hyprland land in
    /// [`NoWm`]: their backends are step 8, and until then the dock is a launcher.
    pub(crate) fn backend(self) -> (Selection, Vec<String>) {
        match self {
            detect::Detected::Niri => {
                let niri = Arc::new(Niri::new());
                let wm: Arc<dyn Wm> = niri.clone();
                (
                    Selection {
                        wm,
                        niri: Some(niri),
                    },
                    Vec::new(),
                )
            }
            detect::Detected::NoWm => (
                Selection {
                    wm: Arc::new(NoWm),
                    niri: None,
                },
                Vec::new(),
            ),
            detect::Detected::Mango => (
                Selection {
                    wm: Arc::new(NoWm),
                    niri: None,
                },
                vec![
                    "Mango is not wired yet (step 8); pinned apps launch, running windows are \
                     unavailable"
                        .to_owned(),
                ],
            ),
            detect::Detected::Hyprland => (
                Selection {
                    wm: Arc::new(NoWm),
                    niri: None,
                },
                vec![
                    "Hyprland is not wired yet (step 8); pinned apps launch, running windows are \
                     unavailable"
                        .to_owned(),
                ],
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use detect::Detected;

    #[test]
    fn scenes_and_headless_runs_never_start_the_wm_layer() {
        assert!(starts(false, std::iter::empty::<String>()));
        assert!(!starts(true, std::iter::empty::<String>()));
        assert!(!starts(
            false,
            ["omn-dock".to_owned(), "--scene".to_owned()]
        ));
        assert!(starts(false, ["omn-dock".to_owned()]));
    }

    #[test]
    fn a_selected_compositor_without_a_backend_lands_in_no_wm() {
        let (selection, warnings) = Detected::Niri.backend();
        assert!(
            selection.niri.is_some(),
            "niri exposes its backend for the follow callback"
        );
        assert!(warnings.is_empty());

        let (selection, warnings) = Detected::Mango.backend();
        assert!(selection.niri.is_none());
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].to_lowercase().contains("mango"));
        assert!(selection.wm.windows().is_empty());
    }
}
