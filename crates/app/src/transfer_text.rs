//! Texts of the transfers panel: status lines, percentages and the header
//! summary. Pure functions of a snapshot and the active translations.

use nimbo_config::I18n;
use nimbo_core::{Eta, SizeUnit, format_size};
use nimbo_transfer::{QueueSnapshot, TransferSnapshot, TransferStatus};

/// A byte count with its localized unit, such as "4.2 GB".
pub fn size_text(i18n: &I18n, bytes: u64) -> String {
    let size = format_size(bytes);
    let unit = match size.unit {
        SizeUnit::Kb => "units.kilobyte",
        SizeUnit::Mb => "units.megabyte",
        SizeUnit::Gb => "units.gigabyte",
        SizeUnit::Tb => "units.terabyte",
    };
    format!("{} {}", size.value_string(), i18n.t(unit))
}

/// A transfer rate, such as "38.4 MB/s".
pub fn speed_text(i18n: &I18n, bytes_per_second: u64) -> String {
    i18n.t_with(
        "units.per_second",
        &[("size", &size_text(i18n, bytes_per_second))],
    )
}

/// Time left, such as "42 s" or "3 min".
pub fn eta_text(i18n: &I18n, eta: Eta) -> String {
    let (key, value) = match eta {
        Eta::Seconds(value) => ("duration.seconds", value),
        Eta::Minutes(value) => ("duration.minutes", value),
    };
    i18n.t_with(key, &[("value", &value.to_string())])
}

/// The completed share as a whole percentage, or `None` when the total is
/// unknown.
pub fn percent_label(transfer: &TransferSnapshot) -> Option<String> {
    transfer
        .progress()
        .map(|fraction| format!("{}%", (fraction * 100.0).floor() as u32))
}

/// The bar fill in `0.0..=1.0`; an unknown total shows an empty bar.
pub fn bar_fraction(transfer: &TransferSnapshot) -> f32 {
    transfer.progress().unwrap_or(0.0) as f32
}

/// The line under a transfer's bar. For a failed transfer this is the error
/// text only; the view appends the retry link.
pub fn status_text(i18n: &I18n, transfer: &TransferSnapshot) -> String {
    let done = size_text(i18n, transfer.done_bytes);
    let known_total = transfer.total_bytes > 0;
    let total = size_text(i18n, transfer.total_bytes);
    match transfer.status {
        TransferStatus::Active => {
            let speed = speed_text(i18n, transfer.bytes_per_second);
            if !known_total {
                return i18n.t_with(
                    "transfers.active_unknown_total",
                    &[("done", &done), ("speed", &speed)],
                );
            }
            match transfer.eta {
                Some(eta) => i18n.t_with(
                    "transfers.active",
                    &[
                        ("done", &done),
                        ("total", &total),
                        ("speed", &speed),
                        ("eta", &eta_text(i18n, eta)),
                    ],
                ),
                None => i18n.t_with(
                    "transfers.active_no_eta",
                    &[("done", &done), ("total", &total), ("speed", &speed)],
                ),
            }
        }
        TransferStatus::Paused if known_total => {
            i18n.t_with("transfers.paused", &[("done", &done), ("total", &total)])
        }
        TransferStatus::Paused => i18n.t_with("transfers.paused_unknown_total", &[("done", &done)]),
        TransferStatus::Queued => i18n.t("transfers.queued").to_owned(),
        TransferStatus::Done => {
            let size = if known_total { &total } else { &done };
            let key = if transfer.md5_verified {
                "transfers.completed"
            } else {
                "transfers.completed_unverified"
            };
            i18n.t_with(key, &[("total", size)])
        }
        TransferStatus::Error => {
            let reason = transfer.error.as_deref().unwrap_or_default();
            i18n.t_with("transfers.error", &[("reason", reason)])
        }
        TransferStatus::Canceled => String::new(),
    }
}

/// The popover header's second line: pending count and combined speed, or
/// the all-done message.
pub fn header_summary(i18n: &I18n, queue: &QueueSnapshot) -> String {
    if queue.pending == 0 {
        return i18n.t("transfers.all_done").to_owned();
    }
    let pending = i18n.plural_with("transfers.pending", queue.pending as u64, &[]);
    if queue.bytes_per_second == 0 {
        return pending;
    }
    i18n.t_with(
        "transfers.speed_summary",
        &[
            ("pending", &pending),
            ("speed", &speed_text(i18n, queue.bytes_per_second)),
        ],
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use nimbo_config::embedded;
    use nimbo_transfer::{TransferId, TransferKind};

    use super::*;

    const MB: u64 = 1 << 20;
    const GB: u64 = 1 << 30;

    fn transfer(status: TransferStatus) -> TransferSnapshot {
        TransferSnapshot {
            id: TransferId(1),
            kind: TransferKind::Upload,
            name: "video.mp4".to_owned(),
            local_path: PathBuf::from("video.mp4"),
            status,
            done_bytes: 2 * GB,
            total_bytes: 4 * GB,
            bytes_per_second: 40 * MB,
            eta: Some(Eta::Seconds(42)),
            md5_verified: true,
            error: None,
        }
    }

    fn text(language: &str, snapshot: &TransferSnapshot) -> String {
        status_text(&embedded::i18n(language).unwrap(), snapshot)
    }

    #[test]
    fn active_line_has_progress_speed_and_eta() {
        let active = transfer(TransferStatus::Active);
        assert_eq!(
            text("es", &active),
            "2.0 GB de 4.0 GB · 40.0 MB/s · 42 s restantes"
        );
        assert_eq!(
            text("en", &active),
            "2.0 GB of 4.0 GB · 40.0 MB/s · 42 s left"
        );
    }

    #[test]
    fn active_line_without_eta_or_total_drops_those_parts() {
        let mut active = transfer(TransferStatus::Active);
        active.eta = None;
        assert_eq!(text("en", &active), "2.0 GB of 4.0 GB · 40.0 MB/s");
        active.total_bytes = 0;
        assert_eq!(text("en", &active), "2.0 GB · 40.0 MB/s");
    }

    #[test]
    fn minutes_remaining() {
        let mut active = transfer(TransferStatus::Active);
        active.eta = Some(Eta::Minutes(3));
        assert_eq!(
            text("es", &active),
            "2.0 GB de 4.0 GB · 40.0 MB/s · 3 min restantes"
        );
    }

    #[test]
    fn paused_and_queued_lines() {
        let mut paused = transfer(TransferStatus::Paused);
        assert_eq!(text("es", &paused), "En pausa · 2.0 GB de 4.0 GB");
        paused.total_bytes = 0;
        assert_eq!(text("en", &paused), "Paused · 2.0 GB");
        assert_eq!(text("es", &transfer(TransferStatus::Queued)), "En cola");
    }

    #[test]
    fn completed_line_mentions_verification_only_when_it_happened() {
        let mut done = transfer(TransferStatus::Done);
        done.done_bytes = done.total_bytes;
        assert_eq!(text("es", &done), "Completado · 4.0 GB · MD5 verificado");
        done.md5_verified = false;
        assert_eq!(text("en", &done), "Completed · 4.0 GB");
        done.total_bytes = 0;
        assert_eq!(text("en", &done), "Completed · 4.0 GB");
    }

    #[test]
    fn error_line_carries_the_reason() {
        let mut failed = transfer(TransferStatus::Error);
        failed.error = Some("quota exceeded".to_owned());
        assert_eq!(text("en", &failed), "Error: quota exceeded");
        failed.error = None;
        assert_eq!(text("en", &failed), "Error: ");
    }

    #[test]
    fn percentages_are_floored() {
        let mut active = transfer(TransferStatus::Active);
        active.done_bytes = 999;
        active.total_bytes = 1000;
        assert_eq!(percent_label(&active).as_deref(), Some("99%"));
        active.total_bytes = 0;
        assert_eq!(percent_label(&active), None);
        assert_eq!(bar_fraction(&active), 0.0);
        assert_eq!(
            percent_label(&transfer(TransferStatus::Done)).as_deref(),
            Some("100%")
        );
    }

    #[test]
    fn header_summary_reflects_the_queue() {
        let es = embedded::i18n("es").unwrap();
        let mut queue = QueueSnapshot::default();
        assert_eq!(header_summary(&es, &queue), "Todo subido");
        queue.pending = 3;
        assert_eq!(header_summary(&es, &queue), "3 pendientes");
        queue.bytes_per_second = 38 * MB + MB * 2 / 5;
        assert_eq!(header_summary(&es, &queue), "3 pendientes · 38.4 MB/s");
        queue.pending = 1;
        let en = embedded::i18n("en").unwrap();
        assert_eq!(header_summary(&en, &queue), "1 pending · 38.4 MB/s");
    }
}
