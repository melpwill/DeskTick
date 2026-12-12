use std::collections::HashMap;
use std::time::Duration;

use jiff::civil::{Date, DateTime};

use super::model::AlertDef;
use super::schedule::{MinuteOfDay, is_due, minute_of_day};

/// 知らせる時刻かを判定する間隔
pub const CHECK_INTERVAL: Duration = Duration::from_secs(1);

/// 日付と時:分
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct MinuteKey {
    date: Date,
    minute: MinuteOfDay,
}

impl MinuteKey {
    fn of(t: DateTime) -> Self {
        Self {
            date: t.date(),
            minute: minute_of_day(t),
        }
    }
}

/// アプリの起動中に時刻が来たアラートを、1分に1回だけ選ぶ
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlertScheduler {
    /// 起動した分には知らせない（起動しただけで通知が出ないように）
    started: MinuteKey,
    last_fired: HashMap<String, MinuteKey>,
}

impl AlertScheduler {
    #[must_use]
    pub fn new(now: DateTime) -> Self {
        Self {
            started: MinuteKey::of(now),
            last_fired: HashMap::new(),
        }
    }

    pub fn due<'a>(&mut self, alerts: impl IntoIterator<Item = &'a AlertDef>, now: DateTime) -> Vec<&'a AlertDef> {
        let key = MinuteKey::of(now);
        if key == self.started {
            return Vec::new();
        }
        alerts.into_iter().fold(Vec::new(), |mut fired, a| {
            if self.last_fired.get(&a.id) != Some(&key) && is_due(a, now) {
                self.last_fired.insert(a.id.clone(), key);
                fired.push(a);
            }
            fired
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alerts::AlertsSettings;
    use jiff::civil::date;

    // 2026-10-12は月曜日
    fn mon(h: i8, m: i8, s: i8) -> DateTime {
        date(2026, 10, 12).at(h, m, s, 0)
    }

    fn ids(alerts: &[&AlertDef]) -> Vec<String> {
        alerts.iter().map(|a| a.id.clone()).collect()
    }

    #[test]
    fn 時刻が来たアラートを1分に1回だけ選ぶ() {
        let alerts = AlertsSettings::default();
        let mut s = AlertScheduler::new(mon(11, 0, 0));
        assert_eq!(ids(&s.due(alerts.iter(), mon(12, 0, 0))), ["lunch"]);
        assert_eq!(ids(&s.due(alerts.iter(), mon(12, 0, 59))), Vec::<String>::new());
        assert_eq!(ids(&s.due(alerts.iter(), mon(12, 1, 0))), Vec::<String>::new());
    }

    #[test]
    fn 起動した分には知らせない() {
        let alerts = AlertsSettings::default();
        let mut s = AlertScheduler::new(mon(12, 0, 30));
        assert_eq!(ids(&s.due(alerts.iter(), mon(12, 0, 40))), Vec::<String>::new());
        assert_eq!(
            ids(&s.due(alerts.iter(), date(2026, 10, 13).at(12, 0, 0, 0))),
            ["lunch"]
        );
    }

    #[test]
    fn 同じidのアラートは1分に1つだけ選ぶ() {
        let alerts = AlertsSettings::default();
        let twin = alerts.lunch.clone();
        let mut s = AlertScheduler::new(mon(11, 0, 0));
        assert_eq!(s.due([&alerts.lunch, &twin], mon(12, 0, 0)).len(), 1);
    }
}
