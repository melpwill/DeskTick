use jiff::{SignedDuration, Timestamp};
use serde::Serialize;

use super::NtpError;
use super::packet::NtpSample;
use crate::config::NtpSettings;

/// 失敗したときは、同期の間隔より短ければこの間隔でやり直す
const RETRY_INTERVAL: SignedDuration = SignedDuration::from_mins(5);

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NtpStatus {
    pub enabled: bool,
    pub server: String,
    pub offset_ms: f64,
    pub rtt_ms: Option<f64>,
    pub last_sync: Option<i64>,
    pub error: Option<String>,
    pub syncing: bool,
}

impl NtpStatus {
    fn disabled(server: &str) -> Self {
        Self {
            enabled: false,
            server: server.to_owned(),
            offset_ms: 0.0,
            rtt_ms: None,
            last_sync: None,
            error: None,
            syncing: false,
        }
    }
}

/// 同期を始めたときに受け取り、結果と一緒に返す券
///
/// 問い合わせの間に設定が変わったら、古い券の結果は捨てる
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncTicket {
    generation: u64,
    server: String,
}

impl SyncTicket {
    #[must_use]
    pub fn server(&self) -> &str {
        &self.server
    }
}

/// NTPの同期の状態と、次に同期する時刻
#[derive(Debug, Clone, PartialEq)]
pub struct NtpSync {
    config: Option<NtpSettings>,
    generation: u64,
    status: NtpStatus,
    next_sync_at: Option<Timestamp>,
}

impl Default for NtpSync {
    fn default() -> Self {
        Self {
            config: None,
            generation: 0,
            status: NtpStatus::disabled(""),
            next_sync_at: None,
        }
    }
}

fn interval(cfg: &NtpSettings) -> SignedDuration {
    SignedDuration::from_mins(i64::from(cfg.interval_min.max(1)))
}

impl NtpSync {
    #[must_use]
    pub const fn status(&self) -> &NtpStatus {
        &self.status
    }

    #[must_use]
    #[expect(clippy::cast_possible_truncation, reason = "マイクロ秒より細かい端数は使わない")]
    pub const fn offset(&self) -> SignedDuration {
        SignedDuration::from_micros((self.status.offset_ms * 1000.0) as i64)
    }

    #[must_use]
    pub const fn next_sync_at(&self) -> Option<Timestamp> {
        self.next_sync_at
    }

    pub fn configure(&mut self, next: &NtpSettings, now: Timestamp) -> bool {
        if self.config.as_ref() == Some(next) {
            return false;
        }
        let prev = self.config.replace(next.clone());
        self.generation += 1;
        self.next_sync_at = None;
        if !next.enabled {
            self.status = NtpStatus::disabled(&next.server);
            return false;
        }
        self.status = NtpStatus {
            enabled: true,
            server: next.server.clone(),
            error: None,
            syncing: false,
            ..self.status.clone()
        };
        let needs_sync = prev.is_none_or(|p| !p.enabled || p.server != next.server);
        if !needs_sync {
            self.next_sync_at = Some(now + interval(next));
        }
        needs_sync
    }

    pub fn begin(&mut self) -> Option<SyncTicket> {
        let cfg = self.config.as_ref().filter(|c| c.enabled)?;
        let ticket = SyncTicket {
            generation: self.generation,
            server: cfg.server.clone(),
        };
        self.status.syncing = true;
        self.next_sync_at = None;
        Some(ticket)
    }

    pub fn finish(&mut self, ticket: &SyncTicket, result: Result<NtpSample, NtpError>, now: Timestamp) -> bool {
        let Some(cfg) = self.config.as_ref().filter(|_| ticket.generation == self.generation) else {
            return false;
        };
        let every = interval(cfg);
        self.status.syncing = false;
        match result {
            Ok(sample) => {
                self.status.offset_ms = sample.offset_ms;
                self.status.rtt_ms = Some(sample.rtt_ms);
                self.status.last_sync = Some(now.as_millisecond());
                self.status.error = None;
                self.next_sync_at = Some(now + every);
            }
            Err(e) => {
                self.status.error = Some(e.to_string());
                self.next_sync_at = Some(now + every.min(RETRY_INTERVAL));
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(enabled: bool, server: &str, interval_min: u32) -> NtpSettings {
        NtpSettings {
            enabled,
            server: server.into(),
            interval_min,
        }
    }

    fn t0() -> Timestamp {
        "2026-12-13T00:00:00Z".parse().unwrap()
    }

    fn sample() -> NtpSample {
        NtpSample {
            offset_ms: 12.5,
            rtt_ms: 3.0,
        }
    }

    #[test]
    fn 有効にしたらすぐ同期し_成功したら間隔をあけて次を予定する() {
        let mut s = NtpSync::default();
        assert!(s.configure(&cfg(true, "ntp.nict.jp", 60), t0()));
        let ticket = s.begin().unwrap();
        assert_eq!(ticket.server(), "ntp.nict.jp");
        assert!(s.status().syncing);
        assert!(s.finish(&ticket, Ok(sample()), t0()));
        assert_eq!(
            s.status(),
            &NtpStatus {
                enabled: true,
                server: "ntp.nict.jp".into(),
                offset_ms: 12.5,
                rtt_ms: Some(3.0),
                last_sync: Some(t0().as_millisecond()),
                error: None,
                syncing: false,
            }
        );
        assert_eq!(s.offset(), SignedDuration::from_micros(12_500));
        assert_eq!(s.next_sync_at(), Some(t0() + SignedDuration::from_hours(1)));
    }

    #[test]
    fn 失敗したら前回のずれを残し_早めにやり直す() {
        let mut s = NtpSync::default();
        s.configure(&cfg(true, "a", 60), t0());
        let ticket = s.begin().unwrap();
        s.finish(&ticket, Ok(sample()), t0());
        let ticket = s.begin().unwrap();
        s.finish(&ticket, Err(NtpError::Timeout), t0());
        assert_eq!(s.status().error.as_deref(), Some("タイムアウト"));
        assert!((s.status().offset_ms - 12.5).abs() < f64::EPSILON);
        assert_eq!(s.next_sync_at(), Some(t0() + RETRY_INTERVAL));

        s.configure(&cfg(true, "a", 1), t0());
        let ticket = s.begin().unwrap();
        s.finish(&ticket, Err(NtpError::Timeout), t0());
        assert_eq!(s.next_sync_at(), Some(t0() + SignedDuration::from_mins(1)));
    }

    #[test]
    fn 間隔だけの変更では同期し直さず_サーバーを変えたら同期し直す() {
        let mut s = NtpSync::default();
        s.configure(&cfg(true, "a", 60), t0());
        assert!(!s.configure(&cfg(true, "a", 60), t0()), "同じ設定");
        assert!(!s.configure(&cfg(true, "a", 0), t0()));
        assert_eq!(
            s.next_sync_at(),
            Some(t0() + SignedDuration::from_mins(1)),
            "0分は1分にする"
        );
        assert!(s.configure(&cfg(true, "b", 0), t0()));
        assert!(!s.configure(&cfg(false, "b", 0), t0()));
        assert!(s.configure(&cfg(true, "b", 0), t0()), "無効から有効");
    }

    #[test]
    fn 無効にしたら状態を消し_同期しない() {
        let mut s = NtpSync::default();
        s.configure(&cfg(true, "a", 60), t0());
        let ticket = s.begin().unwrap();
        s.finish(&ticket, Ok(sample()), t0());
        s.configure(&cfg(false, "a", 60), t0());
        assert_eq!(s.status(), &NtpStatus::disabled("a"));
        assert_eq!(s.begin(), None);
        assert_eq!(s.next_sync_at(), None);
        assert_eq!(NtpSync::default().begin(), None);
    }

    #[test]
    fn 設定が変わる前に始めた同期の結果は捨てる() {
        let mut s = NtpSync::default();
        s.configure(&cfg(true, "a", 60), t0());
        let stale = s.begin().unwrap();
        s.configure(&cfg(true, "b", 60), t0());
        assert!(!s.status().syncing, "古い同期は待たない");
        assert!(!s.finish(&stale, Ok(sample()), t0()));
        assert_eq!(s.status().last_sync, None);
    }
}
