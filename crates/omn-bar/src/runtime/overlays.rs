//! The Wi-Fi, control, sound and Bluetooth overlays, one of each per display, and the monitor
//! mask that hides all of a display's surfaces together.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use omn_config::{Mode, Monitors};
use rune::{
    Align, App, ContentSizing, Display, DisplayTarget, ExclusiveZone, KeyPolicy, OverlayHandle,
    OverlayInput, OverlayOptions, OverlaySpec, ScreenEdge, WaylandLayer,
};

use crate::{
    Bar, SURFACE, WINDOW_H, bar, bar::control_center, bar::motion, modules::audio,
    modules::bluetooth, modules::network, modules::usage, theme::palette, theme::settings,
};

use crate::modules::audio::panel::{
    MAX_SCREEN_FRACTION, MIN_H, PANEL_GAP, PANEL_W, State as SoundState,
    on_key as sound_on_key, outside_press as sound_outside_press, view as sound_view,
};


/// Maps a display to the target Rune places an overlay on: its id, or the primary output.
fn target(display: &Display) -> DisplayTarget {
    match &display.id {
        Some(id) => DisplayTarget::Id(id.clone()),
        None => DisplayTarget::Primary,
    }
}

/// This display's Wi-Fi panel, anchored below its icon and never taller than the display allows.
pub(super) fn wifi(
    app: &mut App<Bar>,
    display: &Display,
    height: f32,
    palette: palette::Palette,
    config: &network::config::Config,
    commands: &network::provider::Commands,
    interest: &network::provider::Interest,
    borders: &settings::Borders,
) -> OverlayHandle<network::panel::State> {
    // Never ask for a card taller than what is left below the bar on this display.
    let panel_max = network::panel::MAX_H
        .min((height - SURFACE - network::panel::PANEL_GAP).max(network::panel::MIN_H));
    let mut panel_state = network::panel::State::for_display(
        palette,
        config.clone(),
        commands.clone(),
        interest.clone(),
        display.name.clone(),
        borders.clone(),
    );
    panel_state.max_height = panel_max;
    let panel_handle = app.overlay(
        OverlaySpec {
            name: "omn-bar-wifi",
            size: (network::panel::PANEL_W, network::panel::MIN_H),
            edge: ScreenEdge::Top,
            margin: 0.0,
            align: Align::Start,
            inset: 0.0,
            interactive: true,
            view: network::panel::view,
        }
        .options(OverlayOptions {
            display: target(display),
            input: OverlayInput::All,
            keys: KeyPolicy::OnDemand,
            prewarm: true,
            ..Default::default()
        })
        .sizing(ContentSizing::FitHeight)
        .min_size((network::panel::PANEL_W, network::panel::MIN_H))
        .max_size((network::panel::PANEL_W, panel_max))
        .wayland_layer(WaylandLayer::Overlay)
        .exclusive_zone(ExclusiveZone::Ignore)
        .outside(
            match &display.name {
                Some(name) => format!("omn-bar-wifi-{name}"),
                None => "omn-bar-wifi".to_owned(),
            },
            network::panel::outside_press,
        )
        .on_key(network::panel::on_key),
        panel_state,
    );
    let installed = panel_handle.clone();
    panel_handle.update(move |state, _| state.set_handle(installed.clone()));
    panel_handle
}

/// This display's control card, anchored below the control button.
pub(super) fn controls(
    app: &mut App<Bar>,
    display: &Display,
    height: f32,
    palette: palette::Palette,
    borders: &settings::Borders,
    language: &settings::Language,
) -> OverlayHandle<control_center::State> {
    // The control card never asks for more than what is left below the bar either.
    let control_max = control_center::MAX_H
        .min((height - SURFACE - control_center::PANEL_GAP).max(control_center::MIN_H));
    let mut control_state =
        control_center::State::for_display(palette, borders.clone(), language.clone());
    control_state.max_height = control_max;
    let control_handle = app.overlay(
        OverlaySpec {
            name: "omn-bar-controls",
            size: (control_center::PANEL_W, control_center::MIN_H),
            edge: ScreenEdge::Top,
            margin: 0.0,
            align: Align::Start,
            inset: 0.0,
            interactive: true,
            view: control_center::view,
        }
        .options(OverlayOptions {
            display: target(display),
            input: OverlayInput::All,
            keys: KeyPolicy::OnDemand,
            prewarm: true,
            ..Default::default()
        })
        .sizing(ContentSizing::FitHeight)
        .min_size((control_center::PANEL_W, control_center::MIN_H))
        .max_size((control_center::PANEL_W, control_max))
        .wayland_layer(WaylandLayer::Overlay)
        .exclusive_zone(ExclusiveZone::Ignore)
        .outside(
            match &display.name {
                Some(name) => format!("omn-bar-controls-{name}"),
                None => "omn-bar-controls".to_owned(),
            },
            control_center::outside_press,
        )
        .on_key(control_center::on_key),
        control_state,
    );
    let control_installed = control_handle.clone();
    control_handle.update(move |state, _| state.set_handle(control_installed.clone()));
    control_handle
}

/// This display's sound card, anchored below the volume icon.
pub(super) fn sound(
    app: &mut App<Bar>,
    display: &Display,
    height: f32,
    palette: palette::Palette,
    borders: &settings::Borders,
    audio_commands: &audio::provider::Commands,
    settings_command: &Option<Vec<String>>,
) -> OverlayHandle<SoundState> {
    // The sound card never asks for more than what is left below the bar either, nor more
    // than the share of the display its body can fill before it scrolls.
    let sound_max = (height * MAX_SCREEN_FRACTION)
        .min((height - SURFACE - PANEL_GAP).max(MIN_H));
    let mut sound_state = SoundState::for_display(
        palette,
        borders.clone(),
        audio_commands.clone(),
        settings_command.clone(),
    );
    sound_state.max_height = sound_max;
    let sound_handle = app.overlay(
        OverlaySpec {
            name: "omn-bar-sound",
            size: (PANEL_W, MIN_H),
            edge: ScreenEdge::Top,
            margin: 0.0,
            align: Align::Start,
            inset: 0.0,
            interactive: true,
            view: sound_view,
        }
        .options(OverlayOptions {
            display: target(display),
            input: OverlayInput::All,
            keys: KeyPolicy::OnDemand,
            prewarm: true,
            ..Default::default()
        })
        .sizing(ContentSizing::FitHeight)
        .min_size((PANEL_W, MIN_H))
        .max_size((PANEL_W, sound_max))
        .wayland_layer(WaylandLayer::Overlay)
        .exclusive_zone(ExclusiveZone::Ignore)
        .outside(
            match &display.name {
                Some(name) => format!("omn-bar-sound-{name}"),
                None => "omn-bar-sound".to_owned(),
            },
            sound_outside_press,
        )
        .on_key(sound_on_key),
        sound_state,
    );
    let sound_installed = sound_handle.clone();
    sound_handle.update(move |state, _| state.set_handle(sound_installed.clone()));
    sound_handle
}

/// This display's Bluetooth card, anchored below the Bluetooth icon.
pub(super) fn bluetooth(
    app: &mut App<Bar>,
    display: &Display,
    height: f32,
    palette: palette::Palette,
    borders: &settings::Borders,
    commands: &bluetooth::provider::Commands,
) -> OverlayHandle<bluetooth::panel::State> {
    // Never ask for a card taller than what is left below the bar on this display.
    let panel_max = bluetooth::panel::MAX_H
        .min((height - SURFACE - bluetooth::panel::PANEL_GAP).max(bluetooth::panel::MIN_H));
    let mut panel_state =
        bluetooth::panel::State::for_display(palette, borders.clone(), commands.clone());
    panel_state.max_height = panel_max;
    let width = (display.size.0 as f32 / display.scale.max(0.1) as f32).max(64.0);
    panel_state.display_width = width;
    panel_state.trigger = [width - 90.0, 0.0, 26.0, SURFACE];
    let panel_handle = app.overlay(
        OverlaySpec {
            name: "omn-bar-bluetooth",
            size: (bluetooth::panel::PANEL_W, bluetooth::panel::MIN_H),
            edge: ScreenEdge::Top,
            margin: 0.0,
            align: Align::Start,
            inset: 0.0,
            interactive: true,
            view: bluetooth::panel::view,
        }
        .options(OverlayOptions {
            display: target(display),
            input: OverlayInput::All,
            keys: KeyPolicy::OnDemand,
            prewarm: true,
            ..Default::default()
        })
        .sizing(ContentSizing::FitHeight)
        .min_size((bluetooth::panel::PANEL_W, bluetooth::panel::MIN_H))
        .max_size((bluetooth::panel::PANEL_W, panel_max))
        .wayland_layer(WaylandLayer::Overlay)
        .exclusive_zone(ExclusiveZone::Ignore)
        .outside(
            match &display.name {
                Some(name) => format!("omn-bar-bluetooth-{name}"),
                None => "omn-bar-bluetooth".to_owned(),
            },
            bluetooth::panel::outside_press,
        )
        .on_key(bluetooth::panel::on_key),
        panel_state,
    );
    let installed = panel_handle.clone();
    panel_handle.update(move |state, _| state.set_handle(installed.clone()));
    panel_handle
}

/// The bar itself: one overlay per display, anchored to the top edge and reserving its height.
pub(super) fn bar(
    app: &mut App<Bar>,
    display: &Display,
    setup: bar::Setup,
) -> OverlayHandle<Bar> {
    let width = setup.width;
    let handle = app.overlay(
        OverlaySpec {
            name: "omn-bar",
            size: (width, WINDOW_H),
            edge: ScreenEdge::Top,
            margin: 0.0,
            align: Align::Start,
            inset: 0.0,
            interactive: true,
            view: bar::view::view,
        }
        .options(OverlayOptions {
            display: target(display),
            input: OverlayInput::Regions,
            prewarm: true,
            ..Default::default()
        })
        // Maximized windows start below the bar instead of under it.
        .wayland_layer(WaylandLayer::Top)
        .exclusive_zone(ExclusiveZone::Reserve(SURFACE as u32))
        .span_edge(true)
        // Rasterizes the configured drawings with this display's scale, before the first
        // frame, and hands the overlay's waker to the image cache so a late decode
        // redraws the bar.
        .setup(bar::widgets::items_setup)
        .poll(bar::poll),
        Bar::for_display(setup),
    );
    handle.show();
    handle
}


// --- monitor selection and process-wide manual visibility --------------------------------

/// One change a visibility plan asks the runtime to apply to one display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    /// Restore the reserved zone, map the bar and play its entry.
    Show,
    /// Play the bar's fade/lift, then unmap two documents later in the settle thread.
    HideAnimated,
    /// Unmap the bar and release its reserved zone immediately (monitor deselection).
    HideImmediate,
    /// Close any open Wi-Fi, control, sound or Bluetooth card on this display.
    ClosePanels,
}

/// The actions a monitor or manual-visibility change asks for, plus any selection warnings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MaskPlan {
    pub(crate) changes: Vec<(usize, Change)>,
    pub(crate) warnings: Vec<String>,
}

/// The bar's visibility inputs: the process-wide manual flag, the per-display monitor mask and
/// the effective shown state last applied. The manual flag is never overwritten by a monitor
/// change, so reselecting a display respects whether the bar was manually hidden.
pub(crate) struct Visibility {
    names: Vec<Option<String>>,
    manual_shown: bool,
    selected: Vec<bool>,
    active: Vec<bool>,
}

impl Visibility {
    /// A fresh set of displays, all selected and effectively shown as the overlays start mapped.
    pub(crate) fn new(names: Vec<Option<String>>) -> Self {
        let count = names.len();
        Self {
            names,
            manual_shown: true,
            selected: vec![true; count],
            active: vec![true; count],
        }
    }

    #[cfg(test)]
    pub(crate) fn manual_shown(&self) -> bool {
        self.manual_shown
    }

    #[cfg(test)]
    pub(crate) fn selected(&self) -> &[bool] {
        &self.selected
    }

    /// Which displays the last applied monitor selection picked, by index, so the sampler demand
    /// gate can mirror the mask without holding the visibility lock.
    pub(crate) fn selected_flags(&self) -> &[bool] {
        &self.selected
    }

    #[cfg(test)]
    pub(crate) fn active(&self) -> &[bool] {
        &self.active
    }

    /// Apply a monitor selection against the current manual flag. Selection warnings are
    /// returned once for this call (one per reload/start-up).
    pub(crate) fn apply(&mut self, monitors: &Monitors) -> MaskPlan {
        let mut warnings = Vec::new();
        let previous = self.selected.clone();
        let mut next = Vec::with_capacity(self.names.len());
        for name in &self.names {
            next.push(monitors.matches(name.as_deref(), &mut warnings));
        }
        if monitors.mode == Mode::Selected {
            let known: BTreeSet<&str> = self
                .names
                .iter()
                .filter_map(Option::as_deref)
                .collect();
            for name in &monitors.selected {
                if !known.contains(name.as_str()) {
                    warnings.push(format!(
                        "`monitors.selected`: \"{name}\" is not a connected display; keeping it for a later start"
                    ));
                }
            }
        }
        dedupe(&mut warnings);
        self.selected = next;
        let mut changes = Vec::new();
        for (index, was_selected) in previous.iter().enumerate() {
            let selected = self.selected[index];
            let desired = self.manual_shown && selected;
            if desired && !self.active[index] {
                changes.push((index, Change::Show));
            } else if !desired && self.active[index] {
                changes.push((index, Change::HideImmediate));
            }
            if !selected && *was_selected {
                changes.push((index, Change::ClosePanels));
            }
            self.active[index] = desired;
        }
        MaskPlan { changes, warnings }
    }

    /// Change the process-wide manual flag and diff every display's effective visibility.
    pub(crate) fn set_manual(&mut self, shown: bool) -> MaskPlan {
        if self.manual_shown == shown {
            return MaskPlan::default();
        }
        self.manual_shown = shown;
        let mut changes = Vec::new();
        for index in 0..self.names.len() {
            let desired = shown && self.selected[index];
            if desired && !self.active[index] {
                changes.push((index, Change::Show));
            } else if !desired && self.active[index] {
                changes.push((
                    index,
                    if shown {
                        Change::HideImmediate
                    } else {
                        Change::HideAnimated
                    },
                ));
            }
            self.active[index] = desired;
        }
        MaskPlan::default().with_changes(changes)
    }

    /// Flip the process-wide manual flag; returns the new flag and its plan.
    #[cfg(test)]
    pub(crate) fn toggle(&mut self) -> (bool, MaskPlan) {
        let next = !self.manual_shown;
        (next, self.set_manual(next))
    }
}

impl MaskPlan {
    fn with_changes(mut self, changes: Vec<(usize, Change)>) -> Self {
        self.changes = changes;
        self
    }
}

fn dedupe(warnings: &mut Vec<String>) {
    let mut seen = BTreeSet::new();
    warnings.retain(|warning| seen.insert(warning.clone()));
}

/// The bar's process-wide visibility over every display: the overlays, the shared visibility
/// state and the ticket that cancels a stale animated unmap after a quick show.
#[derive(Clone)]
pub(crate) struct BarGroup {
    bars: Vec<OverlayHandle<Bar>>,
    panels: Vec<OverlayHandle<network::panel::State>>,
    controls: Vec<OverlayHandle<control_center::State>>,
    sounds: Vec<OverlayHandle<audio::panel::State>>,
    bluetooths: Vec<OverlayHandle<bluetooth::panel::State>>,
    state: Arc<Mutex<Visibility>>,
    tickets: Arc<AtomicU64>,
    usage_demand: usage::provider::Demand,
}

impl BarGroup {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        bars: Vec<OverlayHandle<Bar>>,
        panels: Vec<OverlayHandle<network::panel::State>>,
        controls: Vec<OverlayHandle<control_center::State>>,
        sounds: Vec<OverlayHandle<audio::panel::State>>,
        bluetooths: Vec<OverlayHandle<bluetooth::panel::State>>,
        names: Vec<Option<String>>,
        usage_demand: usage::provider::Demand,
    ) -> Self {
        Self {
            bars,
            panels,
            controls,
            sounds,
            bluetooths,
            state: Arc::new(Mutex::new(Visibility::new(names))),
            tickets: Arc::new(AtomicU64::new(0)),
            usage_demand,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Visibility> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Apply a monitor selection live, logging its warnings once per reload/start-up.
    pub(crate) fn apply(&self, monitors: &Monitors) {
        // Copy the selection while the lock is held, then feed the demand gate after releasing
        // it so the gate never runs a channel send under the visibility lock.
        let (plan, selected) = {
            let mut visibility = self.lock();
            let plan = visibility.apply(monitors);
            let selected = visibility.selected_flags().to_vec();
            (plan, selected)
        };
        self.usage_demand.set_selected_all(&selected);
        for warning in &plan.warnings {
            eprintln!("omn-bar: {warning}");
        }
        self.execute(plan.changes);
    }

    /// Process-wide manual hide: fade and lift the bars, then unmap and free the zone.
    pub(crate) fn hide(&self) {
        let plan = self.lock().set_manual(false);
        self.usage_demand.set_manual_shown(false);
        self.execute(plan.changes);
    }

    /// Process-wide manual show: map and restore the selected displays' zones and manual state.
    pub(crate) fn show(&self) {
        let plan = self.lock().set_manual(true);
        self.usage_demand.set_manual_shown(true);
        self.execute(plan.changes);
    }

    fn execute(&self, changes: Vec<(usize, Change)>) {
        let mut hide_animated = false;
        let mut show_any = false;
        for (index, change) in changes {
            match change {
                Change::Show => {
                    if let Some(bar) = self.bars.get(index) {
                        bar.set_exclusive_zone(ExclusiveZone::Reserve(SURFACE as u32));
                        bar.show();
                        bar.update(motion::show_target);
                    }
                    show_any = true;
                }
                Change::HideAnimated => {
                    if let Some(bar) = self.bars.get(index) {
                        bar.update(motion::hide_target);
                    }
                    hide_animated = true;
                }
                Change::HideImmediate => {
                    if let Some(bar) = self.bars.get(index) {
                        bar.hide();
                        bar.set_exclusive_zone(ExclusiveZone::None);
                    }
                }
                Change::ClosePanels => self.close_panels(index),
            }
        }
        if show_any {
            self.tickets.fetch_add(1, Ordering::SeqCst);
        }
        if hide_animated {
            let ticket = self.tickets.fetch_add(1, Ordering::SeqCst) + 1;
            let bars = self.bars.clone();
            let tickets = Arc::clone(&self.tickets);
            std::thread::spawn(move || {
                std::thread::sleep(motion::SETTLE);
                if tickets.load(Ordering::SeqCst) != ticket {
                    return;
                }
                for bar in &bars {
                    bar.hide();
                    bar.set_exclusive_zone(ExclusiveZone::None);
                }
            });
        }
    }

    fn close_panels(&self, index: usize) {
        if let Some(panel) = self.panels.get(index) {
            panel.update(network::panel::close);
        }
        if let Some(control) = self.controls.get(index) {
            control.update(control_center::close);
        }
        if let Some(sound) = self.sounds.get(index) {
            sound.update(audio::panel::close);
        }
        if let Some(bluetooth) = self.bluetooths.get(index) {
            bluetooth.update(bluetooth::panel::close);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Vec<Option<String>> {
        vec![
            Some("DP-1".to_owned()),
            Some("HDMI-A-1".to_owned()),
            None,
        ]
    }

    fn selected(names: &[&str]) -> Monitors {
        Monitors {
            mode: Mode::Selected,
            selected: names.iter().map(|name| (*name).to_owned()).collect(),
        }
    }

    #[test]
    fn all_selects_every_display_including_unnamed() {
        let mut visibility = Visibility::new(names());
        let plan = visibility.apply(&Monitors::default());
        assert!(plan.changes.is_empty());
        assert!(plan.warnings.is_empty());
        assert_eq!(visibility.selected(), &[true, true, true]);
        assert_eq!(visibility.active(), &[true, true, true]);
    }

    #[test]
    fn selected_masks_other_displays_and_their_panels_without_a_show() {
        let mut visibility = Visibility::new(names());
        let plan = visibility.apply(&selected(&["DP-1"]));
        assert_eq!(plan.warnings.len(), 1, "{:?}", plan.warnings);
        assert!(plan.warnings[0].contains("unnamed"), "{:?}", plan.warnings);
        assert_eq!(
            plan.changes,
            vec![
                (1, Change::HideImmediate),
                (1, Change::ClosePanels),
                (2, Change::HideImmediate),
                (2, Change::ClosePanels),
            ],
            "the unselected displays hide and close their panels; no zone is reserved"
        );
        assert_eq!(visibility.selected(), &[true, false, false]);
        assert_eq!(visibility.active(), &[true, false, false]);
    }

    #[test]
    fn empty_selected_hides_every_display() {
        let mut visibility = Visibility::new(names());
        let plan = visibility.apply(&selected(&[]));
        assert_eq!(visibility.active(), &[false, false, false]);
        assert!(plan
            .changes
            .iter()
            .all(|change| !matches!(change.1, Change::Show)));
        assert!(
            plan.changes
                .iter()
                .filter(|(_, change)| *change == Change::HideImmediate)
                .count()
                == 3
        );
    }

    #[test]
    fn manual_hide_survives_monitor_reselection_and_show_restores_only_selected() {
        let mut visibility = Visibility::new(names());
        visibility.apply(&selected(&["DP-1"]));
        let hidden = visibility.set_manual(false);
        assert_eq!(hidden.changes, vec![(0, Change::HideAnimated)]);
        // A monitor reselection while manually hidden must not map anything.
        let reselected = visibility.apply(&selected(&["DP-1"]));
        assert!(
            !reselected
                .changes
                .iter()
                .any(|(_, change)| *change == Change::Show)
        );
        assert!(!visibility.manual_shown());
        assert_eq!(visibility.active(), &[false, false, false]);
        let shown = visibility.set_manual(true);
        assert_eq!(
            shown.changes,
            vec![(0, Change::Show)],
            "manual show restores only the selected display"
        );
        assert_eq!(visibility.active(), &[true, false, false]);
    }

    #[test]
    fn switching_a_display_off_and_on_restores_the_manual_state_and_closes_panels() {
        let mut visibility = Visibility::new(names());
        let off = visibility.apply(&selected(&["HDMI-A-1"]));
        assert_eq!(
            off.changes,
            vec![
                (0, Change::HideImmediate),
                (0, Change::ClosePanels),
                (2, Change::HideImmediate),
                (2, Change::ClosePanels),
            ]
        );
        let on = visibility.apply(&Monitors::default());
        assert_eq!(
            on.changes,
            vec![(0, Change::Show), (2, Change::Show)],
            "both displays come back because the bar was not manually hidden"
        );
        assert!(visibility.selected().iter().all(|selected| *selected));

        // While manually hidden, switching a display back on keeps it hidden until show.
        visibility.set_manual(false);
        let on_hidden = visibility.apply(&Monitors::default());
        assert!(on_hidden.changes.is_empty());
        let shown = visibility.set_manual(true);
        assert_eq!(
            shown.changes,
            vec![
                (0, Change::Show),
                (1, Change::Show),
                (2, Change::Show)
            ]
        );
    }

    #[test]
    fn toggle_flips_the_process_wide_manual_flag() {
        let mut visibility = Visibility::new(names());
        let (shown, plan) = visibility.toggle();
        assert!(!shown);
        assert_eq!(plan.changes.len(), 3);
        assert!(plan
            .changes
            .iter()
            .all(|(_, change)| *change == Change::HideAnimated));
        let (shown, plan) = visibility.toggle();
        assert!(shown);
        assert_eq!(plan.changes, vec![
            (0, Change::Show),
            (1, Change::Show),
            (2, Change::Show)
        ]);
    }

    #[test]
    fn unnamed_displays_and_unknown_names_warn_once_per_reload() {
        let mut visibility = Visibility::new(vec![None, None, Some("DP-1".to_owned())]);
        let plan = visibility.apply(&selected(&["DP-1", "DP-9"]));
        assert_eq!(plan.warnings.len(), 2, "{:?}", plan.warnings);
        assert!(plan.warnings.iter().any(|w| w.contains("unnamed")));
        assert!(plan.warnings.iter().any(|w| w.contains("DP-9")));
        // The second apply is another reload and warns once again, not twice for two unnamed.
        let again = visibility.apply(&selected(&["DP-1", "DP-9"]));
        assert_eq!(again.warnings.len(), 2, "{:?}", again.warnings);
    }
}
