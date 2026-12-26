//! The backend for a session with no window manager.
//!
//! The dock still launches pinned apps; it just has no running set, no focus and no close. Every
//! action is refused instead of being a special case in the caller.

use super::{Window, Wm, WmEvent};

pub(crate) struct NoWm;

impl Wm for NoWm {
    fn windows(&self) -> Vec<Window> {
        Vec::new()
    }

    fn focus(&self, _id: &str) -> bool {
        false
    }

    fn close(&self, _id: &str) -> bool {
        false
    }

    fn subscribe(&self, _on_event: Box<dyn Fn(WmEvent) + Send>) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_wm_reports_nothing_and_refuses_every_press() {
        let wm = NoWm;
        assert!(wm.windows().is_empty());
        assert!(!wm.focus("1"));
        assert!(!wm.close("1"));
        wm.subscribe(Box::new(|_| panic!("NoWm must not emit")));
    }
}
