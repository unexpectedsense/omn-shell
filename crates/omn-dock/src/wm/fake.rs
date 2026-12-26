//! A backend that records what it was asked to do and replays events on demand, for tests.

use std::sync::Mutex;

use super::{Window, Wm, WmEvent};

/// The event callback `Wm::subscribe` takes, named so the field keeps clippy's type-complexity
/// lint quiet.
type Callback = Box<dyn Fn(WmEvent) + Send>;

/// A scripted backend: a fixed window list, recorded presses, and a callback the test drives.
pub(crate) struct Fake {
    windows: Mutex<Vec<Window>>,
    focused: Mutex<Vec<String>>,
    closed: Mutex<Vec<String>>,
    on_event: Mutex<Option<Callback>>,
}

impl Fake {
    pub(crate) fn new(windows: Vec<Window>) -> Self {
        Self {
            windows: Mutex::new(windows),
            focused: Mutex::new(Vec::new()),
            closed: Mutex::new(Vec::new()),
            on_event: Mutex::new(None),
        }
    }

    /// The ids `focus` was asked for, in order.
    pub(crate) fn focused(&self) -> Vec<String> {
        self.focused.lock().expect("the focus log").clone()
    }

    /// The ids `close` was asked for, in order.
    pub(crate) fn closed(&self) -> Vec<String> {
        self.closed.lock().expect("the close log").clone()
    }

    /// Hand `event` to the subscribed callback, if there is one.
    pub(crate) fn emit(&self, event: WmEvent) {
        if let Some(on_event) = self.on_event.lock().expect("the event callback").as_ref() {
            on_event(event);
        }
    }
}

impl Wm for Fake {
    fn windows(&self) -> Vec<Window> {
        self.windows.lock().expect("the fake window list").clone()
    }

    fn focus(&self, id: &str) -> bool {
        self.focused
            .lock()
            .expect("the focus log")
            .push(id.to_owned());
        true
    }

    fn close(&self, id: &str) -> bool {
        self.closed
            .lock()
            .expect("the close log")
            .push(id.to_owned());
        true
    }

    fn subscribe(&self, on_event: Box<dyn Fn(WmEvent) + Send>) {
        *self.on_event.lock().expect("the event callback") = Some(on_event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn window(id: &str) -> Window {
        Window {
            id: id.to_owned(),
            app_id: "org.example.Editor".to_owned(),
            title: "Untitled".to_owned(),
            focused: false,
            urgent: false,
            output: None,
        }
    }

    #[test]
    fn the_fake_records_presses_and_replays_its_events() {
        let fake = Fake::new(vec![window("1")]);
        assert_eq!(fake.windows().len(), 1);
        assert!(fake.focus("1"));
        assert!(fake.close("1"));
        assert_eq!(fake.focused(), vec!["1".to_owned()]);
        assert_eq!(fake.closed(), vec!["1".to_owned()]);

        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        fake.subscribe(Box::new(move |event| {
            sink.lock().expect("the event sink").push(event)
        }));
        fake.emit(WmEvent::Opened);
        fake.emit(WmEvent::Snapshot);
        assert_eq!(
            *seen.lock().expect("the collected events"),
            vec![WmEvent::Opened, WmEvent::Snapshot]
        );
    }
}
