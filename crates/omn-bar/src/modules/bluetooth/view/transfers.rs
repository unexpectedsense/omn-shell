//! Compact incoming OBEX transfer rows: filename, status/progress and a
//! cancel or dismiss button.

use rune::tok;
use rune::{Cursor, El, Family, TextStyle, col, el, row, text};

use crate::i18n::{self, Msg};
use crate::modules::bluetooth::icons::{self, Glyph};
use crate::modules::bluetooth::panel::{self, PANEL_W, State};
use crate::modules::bluetooth::service::obex::{Transfer, TransferStatus};
use crate::theme::palette;

const NAME: TextStyle = TextStyle::new(10.5, 500.0).family(Family::Named("Inter"));
const STATUS: TextStyle = TextStyle::new(9.0, 400.0).family(Family::Named("Inter"));
const ITEM_H: f32 = 23.0;
const ITEM_GAP: f32 = 4.0;

/// Inner height of the transfer section inside the devices body, without the
/// gap that separates it from the list.
pub fn height(state: &State) -> f32 {
    let count = state.data.transfers.len() as f32;
    if count == 0.0 {
        0.0
    } else {
        count * ITEM_H + (count - 1.0) * ITEM_GAP
    }
}

pub(super) fn view(
    state: &State,
    colors: &palette::Colors,
    t: &tok::Theme,
) -> Option<El> {
    if state.data.transfers.is_empty() {
        return None;
    }
    let mut list = col()
        .key("bluetooth-transfers")
        .w_full()
        .gap(ITEM_GAP)
        .role("group")
        .label(i18n::t(Msg::BluetoothTransfers));
    let inner_w = PANEL_W - 2.0 * (super::CARD_PAD + super::border_width(state));
    for (index, transfer) in state.data.transfers.iter().enumerate() {
        list = list.child(item(index, transfer, inner_w, colors, t));
    }
    Some(list)
}

fn item(
    index: usize,
    transfer: &Transfer,
    inner_w: f32,
    colors: &palette::Colors,
    t: &tok::Theme,
) -> El {
    let status = status_label(transfer);
    let terminal = transfer.status.is_terminal();
    let complete = transfer.status == TransferStatus::Complete;
    let action_key = format!("bluetooth-transfer-action-{index}");
    let action_label = if terminal {
        i18n::t(Msg::BluetoothTransferDismiss)
    } else {
        i18n::t(Msg::BluetoothTransferCancel)
    };
    let path = transfer.transfer.clone();
    let action = move |state: &mut State| {
        if terminal {
            panel::dismiss_transfer(state, &path);
        } else {
            panel::cancel_transfer(state, &path);
        }
    };
    let fraction = progress_fraction(transfer);
    let fill_w = (inner_w * fraction).max(0.0);
    let fill = if complete {
        colors.accent
    } else if terminal {
        colors.variant.alpha(0.45)
    } else {
        colors.accent
    };
    let open_label = i18n::t(Msg::BluetoothTransferOpenLocation);
    let mut top = row()
        .w_full()
        .h(18.0)
        .gap(6.0)
        .items_center()
        .child(
            text(transfer.filename.clone())
                .font(NAME)
                .color(colors.base)
                .grow(1.0)
                .single_line()
                .truncate(),
        )
        .child(
            text(status.clone())
                .font(STATUS)
                .color(if complete {
                    colors.accent
                } else {
                    colors.variant
                })
                .single_line(),
        );
    if complete
        && let Some(destination) = transfer.destination.clone()
    {
        top = top.child(
            row()
                .key(format!("bluetooth-transfer-open-{index}"))
                .size(18.0, 18.0)
                .items_center()
                .justify_center()
                .radius(5.0)
                .hover(t.hover)
                .hit()
                .cursor(Cursor::Pointer)
                .role("button")
                .label(open_label)
                .focusable(true)
                .press_on_return()
                .on_press(move |state: &mut State| panel::open_file_location(state, &destination))
                .child(icons::view(
                    Glyph::FolderOpen,
                    icons::SMALL_SLOT,
                    colors.variant,
                )),
        );
    }
    top = top.child(
        row()
            .key(action_key)
            .size(18.0, 18.0)
            .items_center()
            .justify_center()
            .radius(5.0)
            .hover(t.hover)
            .hit()
            .cursor(Cursor::Pointer)
            .role("button")
            .label(action_label)
            .focusable(true)
            .press_on_return()
            .on_press(action)
            .child(icons::view(Glyph::Close, icons::SMALL_SLOT, colors.variant)),
    );
    col()
        .key(format!("bluetooth-transfer-{index}"))
        .w_full()
        .h(ITEM_H)
        .gap(2.0)
        .role("group")
        .label(format!("{}: {status}", transfer.filename))
        .child(top)
        .child(
            el()
                .w_full()
                .h(3.0)
                .radius(1.5)
                .fill(colors.variant.alpha(0.18))
                .child(el().w(fill_w).h(3.0).radius(1.5).fill(fill)),
        )
}

fn progress_fraction(transfer: &Transfer) -> f32 {
    if transfer.status == TransferStatus::Complete {
        return 1.0;
    }
    match transfer.size {
        Some(size) if size > 0 => (transfer.transferred as f64 / size as f64).clamp(0.0, 1.0) as f32,
        _ => 0.0,
    }
}

fn status_label(transfer: &Transfer) -> String {
    match transfer.status {
        TransferStatus::Queued | TransferStatus::Active => match transfer.size {
            Some(size) if size > 0 => {
                let percent = ((transfer.transferred as f64 / size as f64) * 100.0)
                    .round()
                    .clamp(0.0, 100.0) as u32;
                format!("{percent}%")
            }
            _ if transfer.transferred > 0 => panel::format_size(transfer.transferred),
            _ => i18n::t(Msg::BluetoothTransferReceiving),
        },
        TransferStatus::Complete => i18n::t(Msg::BluetoothTransferSaved),
        TransferStatus::Error => i18n::t(Msg::BluetoothTransferFailed),
        TransferStatus::Canceled => i18n::t(Msg::BluetoothTransferCanceled),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transfer(status: TransferStatus, transferred: u64, size: Option<u64>) -> Transfer {
        Transfer {
            transfer: "/org/bluez/obex/server/session0/transfer0".to_owned(),
            address: "50:2F:BB:15:96:DD".to_owned(),
            filename: "photo.jpg".to_owned(),
            size,
            transferred,
            status,
            destination: None,
        }
    }

    #[test]
    fn progress_fraction_and_labels_cover_known_and_unknown_sizes() {
        let half = transfer(TransferStatus::Active, 50, Some(100));
        assert!((progress_fraction(&half) - 0.5).abs() < 0.001);
        assert_eq!(status_label(&half), "50%");
        let unknown = transfer(TransferStatus::Active, 2048, None);
        assert_eq!(progress_fraction(&unknown), 0.0);
        assert_eq!(status_label(&unknown), "2.0 KB");
        let complete = transfer(TransferStatus::Complete, 100, Some(100));
        assert_eq!(progress_fraction(&complete), 1.0);
        assert_eq!(status_label(&complete), "Saved");
        let failed = transfer(TransferStatus::Error, 10, Some(100));
        assert_eq!(status_label(&failed), "Failed");
        let canceled = transfer(TransferStatus::Canceled, 10, Some(100));
        assert_eq!(status_label(&canceled), "Canceled");
    }

    #[test]
    fn section_height_matches_rows_and_gaps() {
        let mut state = State::for_display(
            palette::Palette::default(),
            crate::theme::settings::Borders::detached(true),
            crate::modules::bluetooth::provider::Commands::detached(),
        );
        assert_eq!(height(&state), 0.0);
        state
            .data
            .transfers
            .push(transfer(TransferStatus::Active, 1, Some(2)));
        assert_eq!(height(&state), ITEM_H);
        state
            .data
            .transfers
            .push(transfer(TransferStatus::Active, 1, Some(2)));
        assert_eq!(height(&state), 2.0 * ITEM_H + ITEM_GAP);
    }
}
