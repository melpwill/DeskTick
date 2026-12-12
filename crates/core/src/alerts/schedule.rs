use jiff::civil::DateTime;

use super::model::{AlertDef, AlertSchedule, DayOfWeek, IntervalSchedule, TimesSchedule};

/// 0時からの経過分
pub type MinuteOfDay = u16;

const MINUTES_PER_HOUR: MinuteOfDay = 60;
const HOURS_PER_DAY: MinuteOfDay = 24;

#[must_use]
pub fn parse_hhmm(s: &str) -> Option<MinuteOfDay> {
    let (h, m) = s.split_once(':')?;
    let digits = |x: &str, len: std::ops::RangeInclusive<usize>| {
        (len.contains(&x.len()) && x.bytes().all(|b| b.is_ascii_digit()))
            .then(|| x.parse::<MinuteOfDay>().ok())
            .flatten()
    };
    let hour = digits(h, 1..=2).filter(|&h| h < HOURS_PER_DAY)?;
    let minute = digits(m, 2..=2).filter(|&m| m < MINUTES_PER_HOUR)?;
    Some(hour * MINUTES_PER_HOUR + minute)
}

fn minute_of_day(now: DateTime) -> MinuteOfDay {
    let hour = MinuteOfDay::try_from(now.hour()).unwrap_or_default();
    let minute = MinuteOfDay::try_from(now.minute()).unwrap_or_default();
    hour * MINUTES_PER_HOUR + minute
}

fn is_scheduled_day(s: &AlertSchedule, now: DateTime) -> bool {
    if s.once.is_empty() {
        s.days.contains(&DayOfWeek::from(now.weekday()))
    } else {
        s.once == now.date().to_string()
    }
}

fn matches_times(times: &TimesSchedule, minute: MinuteOfDay) -> bool {
    times.enabled && times.list.iter().any(|t| parse_hhmm(t) == Some(minute))
}

fn matches_interval(iv: &IntervalSchedule, minute: MinuteOfDay) -> bool {
    let (Some(from), Some(to)) = (parse_hhmm(&iv.from), parse_hhmm(&iv.to)) else {
        return false;
    };
    iv.enabled
        && iv.minutes >= 1
        && minute > from
        && minute <= to
        && u32::from(minute - from) % iv.minutes == 0
}

/// `now`を含む1分間に、アラートを知らせるべきか
#[must_use]
pub fn is_due(alert: &AlertDef, now: DateTime) -> bool {
    let minute = minute_of_day(now);
    alert.enabled
        && is_scheduled_day(&alert.schedule, now)
        && (matches_times(&alert.schedule.times, minute)
            || matches_interval(&alert.schedule.interval, minute))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alerts::model::AlertsSettings;
    use jiff::civil::date;

    // 2026-10-12は月曜日、2026-10-10は土曜日
    fn at(y: i16, mo: i8, d: i8, h: i8, mi: i8) -> DateTime {
        date(y, mo, d).at(h, mi, 30, 0)
    }
    fn mon(h: i8, m: i8) -> DateTime {
        at(2026, 10, 12, h, m)
    }
    fn sat(h: i8, m: i8) -> DateTime {
        at(2026, 10, 10, h, m)
    }

    fn alert(f: impl FnOnce(&mut AlertSchedule)) -> AlertDef {
        let mut a = AlertDef::new_custom("t");
        f(&mut a.schedule);
        a
    }

    fn interval(minutes: u32, from: &str, to: &str) -> IntervalSchedule {
        IntervalSchedule {
            enabled: true,
            minutes,
            from: from.into(),
            to: to.into(),
        }
    }

    #[test]
    fn 正しい時刻を読む() {
        assert_eq!(parse_hhmm("00:00"), Some(0));
        assert_eq!(parse_hhmm("9:05"), Some(545));
        assert_eq!(parse_hhmm("23:59"), Some(1439));
    }

    #[test]
    fn 不正な時刻は読まない() {
        for s in [
            "24:00", "12:60", "1200", "123:00", "12:5", "+1:00", "", "ab:cd",
        ] {
            assert_eq!(parse_hhmm(s), None, "{s}");
        }
    }

    #[test]
    fn 既定の定時は平日の18時00分だけ知らせる() {
        let teiji = AlertsSettings::default().teiji;
        assert!(is_due(&teiji, mon(18, 0)));
        assert!(!is_due(&teiji, mon(18, 1)));
        assert!(!is_due(&teiji, sat(18, 0)));
        assert!(!is_due(
            &AlertDef {
                enabled: false,
                ..teiji
            },
            mon(18, 0)
        ));
    }

    #[test]
    fn 間隔は時間帯の開始から数え_開始時刻は含めず終了時刻は含める() {
        let stand = alert(|s| {
            s.interval = interval(30, "09:00", "18:00");
            s.times.enabled = false;
        });
        assert!(!is_due(&stand, mon(9, 0)));
        assert!(is_due(&stand, mon(9, 30)));
        assert!(!is_due(&stand, mon(9, 45)));
        assert!(is_due(&stand, mon(18, 0)));
        assert!(!is_due(&stand, mon(18, 30)));
        assert!(!is_due(&stand, mon(8, 30)));
    }

    #[test]
    fn 指定時刻と一定間隔を併用できる() {
        let a = alert(|s| {
            s.interval = interval(90, "09:00", "18:00");
            s.times.list = vec!["08:15".into(), "12:00".into()];
            s.days = vec![DayOfWeek::MONDAY];
        });
        assert!(is_due(&a, mon(8, 15)));
        assert!(is_due(&a, mon(10, 30)));
        assert!(!is_due(&a, mon(11, 0)));
        assert!(!is_due(&a, at(2026, 10, 13, 8, 15)));
    }

    #[test]
    fn オフのモードと不正な間隔や時間帯は無視する() {
        let off = alert(|s| {
            s.interval = IntervalSchedule {
                enabled: false,
                ..interval(30, "09:00", "18:00")
            };
            s.times = TimesSchedule {
                enabled: false,
                list: vec!["09:30".into()],
            };
        });
        assert!(!is_due(&off, mon(9, 30)));
        for iv in [
            interval(0, "09:00", "18:00"),
            interval(30, "bad", "18:00"),
            interval(30, "09:00", "bad"),
        ] {
            let a = alert(|s| {
                s.interval = iv;
                s.times.enabled = false;
            });
            assert!(!is_due(&a, mon(10, 0)));
        }
    }

    #[test]
    fn 繰り返しなしのアラートは曜日ではなく日付で判定する() {
        let a = alert(|s| {
            s.times.list = vec!["12:00".into()];
            s.days.clear();
            s.once = "2026-10-20".into();
        });
        assert!(is_due(&a, at(2026, 10, 20, 12, 0)));
        assert!(!is_due(&a, at(2026, 10, 21, 12, 0)));
    }

    #[test]
    fn 既定のアラートは同じ分に重ならない() {
        let alerts = AlertsSettings::default();
        for m in 0..24 * 60 {
            let now = mon(i8::try_from(m / 60).unwrap(), i8::try_from(m % 60).unwrap());
            let due = alerts.iter().filter(|a| is_due(a, now)).count();
            assert!(due <= 1, "{now}");
        }
    }
}
