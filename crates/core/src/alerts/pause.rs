use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PauseChoice {
    pub label: &'static str,
    pub minutes: Option<u32>,
}

pub const PAUSE_CHOICES: [PauseChoice; 4] = [
    PauseChoice {
        label: "30分",
        minutes: Some(30),
    },
    PauseChoice {
        label: "1時間",
        minutes: Some(60),
    },
    PauseChoice {
        label: "2時間",
        minutes: Some(120),
    },
    PauseChoice {
        label: "再開するまで",
        minutes: None,
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AlertPause {
    #[default]
    Active,
    Until(Timestamp),
    UntilResumed,
}

impl AlertPause {
    #[must_use]
    pub fn start(minutes: Option<u32>, now: Timestamp) -> Self {
        minutes.map_or(Self::UntilResumed, |m| {
            Self::Until(now + SignedDuration::from_mins(i64::from(m)))
        })
    }

    #[must_use]
    pub fn is_paused(self, now: Timestamp) -> bool {
        match self {
            Self::Active => false,
            Self::Until(t) => now < t,
            Self::UntilResumed => true,
        }
    }

    /// 時刻が過ぎていれば再開した状態にする
    #[must_use]
    pub fn settle(self, now: Timestamp) -> Self {
        if self.is_paused(now) { self } else { Self::Active }
    }

    #[must_use]
    pub const fn resume_at(self) -> Option<Timestamp> {
        match self {
            Self::Until(t) => Some(t),
            Self::Active | Self::UntilResumed => None,
        }
    }

    #[must_use]
    pub fn until_text(self, tz: &TimeZone) -> Option<String> {
        match self {
            Self::Active => None,
            Self::Until(t) => Some(tz.to_datetime(t).strftime("%H:%Mまで").to_string()),
            Self::UntilResumed => Some("再開するまで".to_owned()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::tz::offset;

    fn t0() -> Timestamp {
        "2026-12-13T06:00:00Z".parse().unwrap()
    }

    #[test]
    fn 決めた時間だけ止め_過ぎたら再開する() {
        let p = AlertPause::start(Some(30), t0());
        let end = t0() + SignedDuration::from_mins(30);
        assert_eq!(p.resume_at(), Some(end));
        assert!(p.is_paused(end - SignedDuration::from_secs(1)));
        assert!(!p.is_paused(end));
        assert_eq!(p.settle(t0()), p);
        assert_eq!(p.settle(end), AlertPause::Active);
    }

    #[test]
    fn 再開するまで止める() {
        let p = AlertPause::start(None, t0());
        assert_eq!(p, AlertPause::UntilResumed);
        assert!(p.is_paused(t0() + SignedDuration::from_hours(1000)));
        assert_eq!(p.resume_at(), None);
        assert!(!AlertPause::default().is_paused(t0()));
        assert_eq!(AlertPause::Active.resume_at(), None);
    }

    #[test]
    fn 再開する時刻をローカル時刻で表す() {
        let jst = TimeZone::fixed(offset(9));
        assert_eq!(
            AlertPause::start(Some(90), t0()).until_text(&jst).as_deref(),
            Some("16:30まで")
        );
        assert_eq!(
            AlertPause::UntilResumed.until_text(&jst).as_deref(),
            Some("再開するまで")
        );
        assert_eq!(AlertPause::Active.until_text(&jst), None);
        assert_eq!(PAUSE_CHOICES.map(|c| c.minutes), [Some(30), Some(60), Some(120), None]);
    }
}
