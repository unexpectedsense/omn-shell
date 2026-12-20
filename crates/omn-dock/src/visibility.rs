//! Per-display dock visibility: manual hide, auto-hide and the pure decision rules.
//!
//! The dock keeps three separate inputs per display: the monitor/content mask, the manual hide
//! flag and the auto-hide flag. Effective visibility is `selected_content && !manual_hidden &&
//! !auto_hidden`. The auto-hide deadline follows one rule: while the dock is effectively visible,
//! auto-hide is on, no menu is open and the pointer is outside the band, a deadline of
//! `autoHide.delay` seconds is running from the moment that state began.

use std::sync::Arc;

/// Effective visibility from the three separate inputs.
#[allow(dead_code)] // read by the hub's status/toggle once the control socket lands
pub(crate) fn effective(selected_content: bool, manual_hidden: bool, auto_hidden: bool) -> bool {
    selected_content && !manual_hidden && !auto_hidden
}

/// One display's visibility inputs and auto-hide deadline on the runtime's poll clock.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Gate {
    pub(crate) manual_hidden: bool,
    pub(crate) auto_hidden: bool,
    pub(crate) pointer_inside: bool,
    pub(crate) menu_open: bool,
    /// Absolute deadline in seconds on the runtime's poll clock.
    pub(crate) deadline: Option<f64>,
}

impl Gate {
    /// Effective visibility for this display's selected content mask.
    #[allow(dead_code)] // read by the hub's status/toggle once the control socket lands
    pub(crate) fn visible(&self, selected_content: bool) -> bool {
        effective(selected_content, self.manual_hidden, self.auto_hidden)
    }

    /// Re-evaluate the timer after an off-poll state change (a push, a config reload, a visibility
    /// command, a pointer or menu transition). A missing deadline is left for the next poll,
    /// which starts it from the runtime clock's `now`; a running one stays while its conditions
    /// still hold.
    pub(crate) fn resync(&mut self, enabled: bool, selected_content: bool) {
        if !enabled {
            self.auto_hidden = false;
            self.deadline = None;
            return;
        }
        let eligible = selected_content && !self.manual_hidden;
        if !eligible || self.auto_hidden || self.pointer_inside || self.menu_open {
            self.deadline = None;
        }
    }

    /// Advance the timer to `now`; returns whether `auto_hidden` changed. An eligible visible
    /// dock with no deadline starts one at `now + delay`; an elapsed deadline collapses it.
    pub(crate) fn tick(
        &mut self,
        now: f64,
        enabled: bool,
        delay_secs: f64,
        selected_content: bool,
    ) -> bool {
        let before = self.auto_hidden;
        if !enabled {
            self.auto_hidden = false;
            self.deadline = None;
            return before != self.auto_hidden;
        }
        let eligible = selected_content && !self.manual_hidden;
        if !eligible || self.auto_hidden || self.pointer_inside || self.menu_open {
            self.deadline = None;
            return false;
        }
        let deadline = *self.deadline.get_or_insert(now + delay_secs.max(0.0));
        if now >= deadline {
            self.auto_hidden = true;
            self.deadline = None;
            return !before;
        }
        false
    }

    /// The pointer entered the dock band: any pending collapse is cancelled.
    pub(crate) fn enter_band(&mut self) {
        self.pointer_inside = true;
        self.deadline = None;
    }

    /// The pointer left the dock band: the delay starts again from the next poll.
    pub(crate) fn leave_band(&mut self) {
        self.pointer_inside = false;
        self.deadline = None;
    }

    /// A menu opened or closed: the timer freezes while it is open and restarts once it closes.
    pub(crate) fn menu(&mut self, open: bool) {
        self.menu_open = open;
        self.deadline = None;
    }

    /// Clear auto-hide state without touching the manual flag.
    pub(crate) fn clear_auto(&mut self) {
        self.auto_hidden = false;
        self.deadline = None;
    }

    /// Reveal an auto-hidden dock on a trigger-strip entry, if it is otherwise eligible. Returns
    /// whether this call revealed it.
    pub(crate) fn reveal(&mut self, selected_content: bool, inside_band: bool) -> bool {
        if !self.auto_hidden || !selected_content || self.manual_hidden {
            return false;
        }
        self.auto_hidden = false;
        self.pointer_inside = inside_band;
        self.deadline = None;
        true
    }
}

/// The result of one display's poll: whether its view changed, its new auto-hide flag and the
/// deadline the poll should sleep until.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PollOutcome {
    pub(crate) changed: bool,
    pub(crate) auto_hidden: bool,
    pub(crate) deadline: Option<f64>,
}

/// What the dock state calls on the hub for its display, and the one hook whose wake it drives.
pub(crate) trait Link: Send + Sync {
    /// The pointer entered (`true`) or left (`false`) this display's dock band.
    fn pointer(&self, index: usize, inside: bool);
    /// This display's window menu opened (`true`) or closed (`false`).
    fn menu(&self, index: usize, open: bool);
    /// The pointer entered this display's trigger strip; returns whether the dock was revealed.
    fn reveal(&self, index: usize, inside_band: bool) -> bool;
    /// Run this display's auto-hide deadline at `now` on the runtime clock.
    fn poll_display(&self, index: usize, now: f64) -> PollOutcome;
}

/// A dock's link to the hub and the display index it owns.
#[derive(Clone)]
pub(crate) struct DockLink {
    pub(crate) hub: Arc<dyn Link>,
    pub(crate) index: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effective_is_the_conjunction_of_all_three_inputs() {
        assert!(effective(true, false, false));
        assert!(!effective(false, false, false));
        assert!(!effective(true, true, false));
        assert!(!effective(true, false, true));
        assert!(!effective(true, true, true));
    }

    #[test]
    fn deadline_starts_after_the_delay_and_expires_only_while_outside() {
        let mut gate = Gate::default();
        assert!(!gate.tick(0.0, true, 0.5, true));
        assert_eq!(gate.deadline, Some(0.5));
        assert!(!gate.auto_hidden);
        assert!(!gate.tick(0.49, true, 0.5, true));
        assert_eq!(gate.deadline, Some(0.5), "the deadline does not slide");
        assert!(gate.tick(0.5, true, 0.5, true));
        assert!(gate.auto_hidden);
        assert_eq!(gate.deadline, None);
        assert!(!gate.visible(true));
    }

    #[test]
    fn pointer_entry_cancels_and_leave_restarts_the_deadline() {
        let mut gate = Gate::default();
        gate.tick(0.0, true, 0.5, true);
        gate.enter_band();
        assert_eq!(gate.deadline, None);
        assert!(!gate.tick(2.0, true, 0.5, true));
        assert!(!gate.auto_hidden);
        gate.leave_band();
        assert!(!gate.tick(2.0, true, 0.5, true));
        assert_eq!(gate.deadline, Some(2.5));
        assert!(gate.tick(2.5, true, 0.5, true));
    }

    #[test]
    fn menu_open_freezes_and_close_restarts_only_when_outside() {
        let mut gate = Gate::default();
        gate.tick(0.0, true, 0.5, true);
        gate.menu(true);
        assert_eq!(gate.deadline, None);
        assert!(!gate.tick(5.0, true, 0.5, true));
        assert!(!gate.auto_hidden);
        gate.menu(false);
        assert!(!gate.tick(5.0, true, 0.5, true));
        assert_eq!(gate.deadline, Some(5.5));

        let mut outside = Gate::default();
        outside.menu(true);
        outside.menu(false);
        assert!(!outside.tick(1.0, true, 0.25, true));
        assert_eq!(outside.deadline, Some(1.25));
    }

    #[test]
    fn disabled_auto_hide_clears_pending_and_hidden_state() {
        let mut gate = Gate::default();
        gate.tick(0.0, true, 0.5, true);
        gate.resync(false, true);
        assert_eq!(gate.deadline, None);
        assert!(!gate.auto_hidden);
        gate.tick(0.0, true, 0.0, true);
        assert!(gate.auto_hidden);
        gate.resync(false, true);
        assert!(!gate.auto_hidden);
        assert!(!gate.tick(1.0, false, 0.5, true));
    }

    #[test]
    fn manual_hide_stops_the_timer_and_no_content_never_starts_one() {
        let mut gate = Gate {
            manual_hidden: true,
            ..Gate::default()
        };
        assert!(!gate.tick(0.0, true, 0.5, true));
        assert_eq!(gate.deadline, None);
        gate.manual_hidden = false;
        gate.tick(0.0, true, 0.5, false);
        assert_eq!(gate.deadline, None);
        assert!(!gate.tick(1.0, true, 0.5, false));
    }

    #[test]
    fn reveal_only_while_auto_hidden_and_eligible() {
        let mut gate = Gate {
            auto_hidden: true,
            ..Gate::default()
        };
        assert!(!gate.reveal(false, true), "no content");
        gate.manual_hidden = true;
        assert!(!gate.reveal(true, true), "manual hide wins");
        gate.manual_hidden = false;
        assert!(gate.reveal(true, true));
        assert!(!gate.auto_hidden);
        assert!(gate.pointer_inside);
        assert_eq!(gate.deadline, None);
        assert!(gate.visible(true));
    }

    #[test]
    fn resync_clears_deadlines_when_conditions_fail_and_keeps_a_running_one() {
        let mut gate = Gate::default();
        gate.tick(0.0, true, 1.0, true);
        assert_eq!(gate.deadline, Some(1.0));
        gate.resync(true, true);
        assert_eq!(gate.deadline, Some(1.0), "a running deadline stays");
        gate.manual_hidden = true;
        gate.resync(true, true);
        assert_eq!(gate.deadline, None);
    }

    #[test]
    fn zero_delay_expires_on_the_first_poll() {
        let mut gate = Gate::default();
        assert!(gate.tick(3.0, true, 0.0, true));
        assert!(gate.auto_hidden);
    }
}
