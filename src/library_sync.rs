// SPDX-License-Identifier: GPL-2.0-or-later
//! Format the same live observations for the status bar, settings and journal.
use crate::res;
use daynews_core::webdav::{self, Phase, Progress, Stage, Status, Warnings};

fn pair(first: String, second: String) -> String {
    res::str::activity_pair(res::str::ActivityPair { first, second }).format()
}

fn stage(p: Progress) -> String {
    match p.stage {
        Stage::Preparing => res::str::dav_preparing(),
        Stage::Listing => res::str::dav_listing(),
        Stage::Folder => res::str::dav_folder(),
        Stage::Membership => res::str::dav_membership(),
        Stage::Snapshots => res::str::dav_snapshots(),
        Stage::History => res::str::dav_history(),
        Stage::Downloading => res::str::dav_downloading(),
        Stage::Applying => res::str::dav_applying(),
        Stage::Reconciling => res::str::dav_reconciling(),
        Stage::Uploading => res::str::dav_uploading(),
        Stage::Publishing => res::str::dav_publishing(),
        Stage::Cleanup => res::str::dav_cleanup(),
        Stage::Finalizing => res::str::dav_finalizing(),
        Stage::Reading => res::str::dav_reading(),
        Stage::Writing => res::str::dav_writing(),
    }
    .format()
}

fn queued(s: &Status) -> Option<String> {
    (s.pending > 0 && !s.warnings.counts_unavailable)
        .then(|| res::str::dav_queued(s.pending as f64).format())
}

fn reason(detail: &str) -> String {
    let has = |code| detail.split(" · ").any(|s| s == code);
    if has("credential.unavailable") {
        res::str::dav_credential_locked()
    } else if has("credential.missing") || has("credential.invalid") {
        res::str::dav_credential_missing()
    } else if has("config.missing")
        || has("config.invalid")
        || has("config.unavailable")
        || has("config.save")
    {
        res::str::dav_config_error()
    } else if has("news.webdav.read_only_recovery") || has("db.Deny") {
        res::str::dav_writes_denied()
    } else if has("sync.busy") || has("sync.lock_file") || has("db.Busy") {
        res::str::dav_busy_error()
    } else if (has("network.expensive") || has("network.constrained"))
        && webdav::MANUAL_LIMITED_NETWORKS.get()
    {
        res::str::dav_restricted_manual()
    } else if has("network.expensive") || has("network.constrained") || has("network.cellular") {
        res::str::dav_restricted()
    } else if has("store.unauthorized") || has("HTTP 401") {
        res::str::dav_auth_error()
    } else if has("store.forbidden") || has("HTTP 403") {
        res::str::dav_access_error()
    } else if has("store.insufficient_storage") || has("HTTP 507") {
        res::str::dav_quota_error()
    } else if has("HTTP 429") {
        res::str::dav_rate_error()
    } else if has("timeout") {
        res::str::dav_timeout_error()
    } else if has("dns") {
        res::str::dav_dns_error()
    } else if has("tls") {
        res::str::dav_tls_error()
    } else if has("sync.wrong_space") || has("sync.identity") || has("sync.endpoint_changed") {
        res::str::dav_space_error()
    } else if has("sync.integrity")
        || has("sync.remote_objects_rejected")
        || has("sync.invalid_wire")
        || has("sync.fork")
    {
        res::str::dav_integrity_error()
    } else if has("sync.remote_history_missing") || has("store.incomplete_listing") {
        res::str::dav_missing_error()
    } else if has("sync.database") || detail.starts_with("db.") {
        res::str::dav_database_error()
    } else if has("sync.unsupported_format") {
        res::str::dav_version_error()
    } else if has("connect") || has("store.unavailable") {
        res::str::dav_connect_error()
    } else {
        res::str::dav_sync_error()
    }
    .format()
}

fn warnings(w: &Warnings) -> Vec<String> {
    let mut lines = Vec::new();
    if w.interrupted {
        lines.push(res::str::dav_interrupted().format());
    }
    if w.held > 0 {
        lines.push(
            res::str::dav_held(res::str::DavHeld {
                count: w.held as f64,
                revision: w.required_revision as f64,
            })
            .format(),
        );
    }
    // Held objects and unapplied transactions are independent.
    if w.waiting > 0 {
        lines.push(res::str::dav_waiting(w.waiting as f64).format());
    }
    if w.uploads_deferred {
        lines.push(res::str::dav_uploads_deferred().format());
    }
    if w.downloads_deferred {
        lines.push(res::str::dav_downloads_deferred().format());
    }
    if w.counts_unavailable {
        lines.push(res::str::dav_counts_unavailable().format());
    }
    if w.compaction_capacity_limited {
        lines.push(res::str::dav_capacity().format());
    }
    if w.pending_deletions > 0 {
        lines.push(res::str::dav_deletions(w.pending_deletions as f64).format());
    }
    if w.repaired_history {
        lines.push(res::str::dav_repaired().format());
    }
    lines
}

pub fn activity_detail(outcome: &str, detail: &str) -> String {
    if outcome == "warning"
        && let Ok(w) = serde_json::from_str::<Warnings>(detail)
    {
        return warnings(&w).join("\n");
    }
    if matches!(outcome, "error" | "warning")
        && ([
            "sync.",
            "db.",
            "config.",
            "credential.",
            "network.",
            "store.",
            "dav.",
        ]
        .iter()
        .any(|p| detail.starts_with(p))
            || matches!(detail, "timeout" | "dns" | "tls" | "connect"))
    {
        let mut lines = vec![reason(detail)];
        let mut codes = Vec::new();
        for part in detail.split(" · ") {
            if let Some(ms) = part
                .strip_prefix("operation_ms=")
                .and_then(|v| v.parse::<u64>().ok())
            {
                lines.push(res::str::activity_failed_request(ms as f64).format());
            } else if let Some(count) = part
                .strip_prefix("operations=")
                .and_then(|v| v.parse::<u64>().ok())
            {
                lines.push(res::str::dav_operations(count as f64).format());
            } else {
                codes.push(part);
            }
        }
        lines.push(codes.join(" · "));
        return lines.join("\n");
    }
    detail.to_owned()
}

fn retry(s: &Status) -> Option<String> {
    match s.phase {
        Phase::Attention => Some(res::str::dav_manual_retry().format()),
        Phase::Ready | Phase::Failed => webdav::next_attempt()
            .map(|at| res::str::dav_next(crate::format::local_time(at) as f64).format()),
        _ => None,
    }
}

/// On phones the center of the bottom toolbar only has room for two short lines.
pub fn compact(p: Progress) -> String {
    let time = match p.remaining {
        Some(seconds) => res::str::dav_short_eta(crate::accounts::duration(seconds)).format(),
        None => crate::accounts::duration(p.elapsed),
    };
    let counts = match p.total {
        Some(n) => pair(
            res::str::dav_left(n.saturating_sub(p.completed) as f64).format(),
            time,
        ),
        None => pair(res::str::dav_operations(p.operations as f64).format(), time),
    };
    format!("{}\n{counts}", stage(p))
}

pub fn summary(s: &Status) -> Option<String> {
    if let Some(p) = s.progress {
        let mut text = stage(p);
        if let Some(total) = p.total {
            text = pair(
                text,
                res::str::dav_left(total.saturating_sub(p.completed) as f64).format(),
            );
        }
        if p.total.is_none() && p.operations > 0 {
            text = pair(text, res::str::dav_operations(p.operations as f64).format());
        }
        if (p.stage != Stage::Uploading || p.total.is_none())
            && let Some(count) = queued(s)
        {
            text = pair(text, count);
        }
        let time = match p.remaining {
            Some(seconds) => res::str::dav_eta(crate::accounts::duration(seconds)).format(),
            None => res::str::dav_elapsed(crate::accounts::duration(p.elapsed)).format(),
        };
        return Some(pair(text, time));
    }
    let (issue, info) = idle_summary(s);
    combine(issue, info)
}

fn combine(first: Option<String>, second: Option<String>) -> Option<String> {
    match (first, second) {
        (Some(a), Some(b)) => Some(pair(a, b)),
        (a, b) => a.or(b),
    }
}

/// Only the first part opens the journal. Queue counts and retry times stay plain.
pub fn idle_summary(s: &Status) -> (Option<String>, Option<String>) {
    let (issue, info) = match s.phase {
        Phase::Ready => (warnings(&s.warnings).into_iter().next(), None),
        Phase::Failed | Phase::Attention => {
            (Some(reason(s.detail.as_deref().unwrap_or_default())), None)
        }
        Phase::Paused => (None, Some(res::str::dav_pause_status().format())),
        Phase::ReadOnly => return (Some(res::str::dav_read_only().format()), None),
        _ => return (None, None),
    };
    let info = combine(info, queued(s));
    if issue.is_none() && info.is_none() {
        return (None, None);
    }
    (issue, combine(info, retry(s)))
}

pub fn details(s: &Status) -> String {
    let mut lines = Vec::new();
    if let Some(p) = s.progress {
        if let Some(total) = p.total {
            lines.push(
                res::str::dav_completed(res::str::DavCompleted {
                    done: p.completed as f64,
                    total: total as f64,
                    left: total.saturating_sub(p.completed) as f64,
                })
                .format(),
            );
        }
        lines.push(if p.total.is_some_and(|total| total > p.completed) {
            crate::accounts::timing(p.elapsed, p.remaining)
        } else {
            res::str::dav_elapsed(crate::accounts::duration(p.elapsed)).format()
        });
        lines.push(
            res::str::dav_transferred(res::str::DavTransferred {
                operations: p.operations as f64,
                sent: p.sent as f64,
                received: p.received as f64,
            })
            .format(),
        );
    } else if matches!(s.phase, Phase::Failed | Phase::Attention | Phase::ReadOnly) {
        lines.push(reason(s.detail.as_deref().unwrap_or_default()));
    }
    if !s
        .progress
        .is_some_and(|p| p.stage == Stage::Uploading && p.total.is_some())
    {
        lines.extend(queued(s));
    }
    lines.extend(warnings(&s.warnings));
    if !lines.is_empty() {
        lines.extend(retry(s));
    }
    lines.join("\n")
}

pub fn title(s: &Status) -> String {
    if let Some(p) = s.progress {
        return stage(p);
    }
    match s.phase {
        Phase::Disabled => res::str::dav_disabled(),
        Phase::Working => res::str::sync_working(),
        Phase::Ready
            if s.pending > 0 || s.warnings.incomplete() || s.warnings.counts_unavailable =>
        {
            res::str::dav_incomplete()
        }
        Phase::Ready => res::str::sync_ready(),
        Phase::Restart => res::str::dav_restart(),
        Phase::Failed => res::str::dav_failed(),
        Phase::Attention => res::str::dav_attention(),
        Phase::ReadOnly => res::str::dav_read_only(),
        Phase::Paused => res::str::dav_paused(),
        Phase::DisconnectRestart => res::str::dav_disconnect_restart(),
    }
    .format()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restricted_network_guidance_tracks_the_manual_sync_setting() {
        res::locales::install();
        day_piece_settings::install_store(day_piece_settings::MemoryStore::default());
        for code in ["network.expensive", "network.constrained"] {
            assert_eq!(reason(code), res::str::dav_restricted_manual().format());
        }
        assert_eq!(
            reason("network.cellular"),
            res::str::dav_restricted().format()
        );
        webdav::MANUAL_LIMITED_NETWORKS.set(false);
        assert_eq!(
            reason("network.expensive"),
            res::str::dav_restricted().format()
        );
    }

    #[test]
    fn only_journal_messages_are_links() {
        res::locales::install();
        let mut status = Status {
            phase: Phase::Ready,
            pending: 2,
            ..Status::default()
        };
        assert_eq!(idle_summary(&status).0, None);
        assert!(idle_summary(&status).1.is_some());

        status.phase = Phase::Attention;
        status.detail = Some("credential.missing".into());
        let (issue, info) = idle_summary(&status);
        assert_eq!(issue, Some(res::str::dav_credential_missing().format()));
        assert_eq!(
            info,
            Some(pair(
                queued(&status).unwrap(),
                res::str::dav_manual_retry().format()
            ))
        );
        assert_eq!(summary(&status), combine(issue, info));

        status.phase = Phase::Failed;
        assert!(idle_summary(&status).0.is_some());
        status.phase = Phase::ReadOnly;
        assert_eq!(
            idle_summary(&status),
            (Some(res::str::dav_read_only().format()), None)
        );
        status.phase = Phase::Paused;
        assert!(idle_summary(&status).0.is_none());
        status.phase = Phase::Ready;
        status.warnings.interrupted = true;
        assert_eq!(
            idle_summary(&status).0,
            Some(res::str::dav_interrupted().format())
        );
    }
}
