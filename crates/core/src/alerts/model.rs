use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::config::overlay::{overlay, skip_invalid};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct DayOfWeek(u8);

impl DayOfWeek {
    pub const SUNDAY: Self = Self(0);
    pub const MONDAY: Self = Self(1);
    pub const TUESDAY: Self = Self(2);
    pub const WEDNESDAY: Self = Self(3);
    pub const THURSDAY: Self = Self(4);
    pub const FRIDAY: Self = Self(5);
    pub const SATURDAY: Self = Self(6);

    pub const WEEKDAYS: [Self; 5] = [
        Self::MONDAY,
        Self::TUESDAY,
        Self::WEDNESDAY,
        Self::THURSDAY,
        Self::FRIDAY,
    ];
    pub const EVERY_DAY: [Self; 7] = [
        Self::SUNDAY,
        Self::MONDAY,
        Self::TUESDAY,
        Self::WEDNESDAY,
        Self::THURSDAY,
        Self::FRIDAY,
        Self::SATURDAY,
    ];
}

/// 0〜6でない数字
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("曜日は0〜6で指定してください: {0}")]
pub struct InvalidDayOfWeek(u8);

impl TryFrom<u8> for DayOfWeek {
    type Error = InvalidDayOfWeek;

    fn try_from(n: u8) -> Result<Self, Self::Error> {
        if n <= 6 { Ok(Self(n)) } else { Err(InvalidDayOfWeek(n)) }
    }
}

impl From<DayOfWeek> for u8 {
    fn from(d: DayOfWeek) -> Self {
        d.0
    }
}

impl From<jiff::civil::Weekday> for DayOfWeek {
    fn from(w: jiff::civil::Weekday) -> Self {
        use jiff::civil::Weekday;
        match w {
            Weekday::Sunday => Self::SUNDAY,
            Weekday::Monday => Self::MONDAY,
            Weekday::Tuesday => Self::TUESDAY,
            Weekday::Wednesday => Self::WEDNESDAY,
            Weekday::Thursday => Self::THURSDAY,
            Weekday::Friday => Self::FRIDAY,
            Weekday::Saturday => Self::SATURDAY,
        }
    }
}

/// 通知の出し方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AlertMode {
    Toast,
    Dialog,
}

/// 一定間隔で知らせる設定
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntervalSchedule {
    pub enabled: bool,
    pub minutes: u32,
    pub from: String,
    pub to: String,
}

/// 決まった時刻に知らせる設定
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimesSchedule {
    pub enabled: bool,
    #[serde(deserialize_with = "skip_invalid")]
    pub list: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlertSchedule {
    pub interval: IntervalSchedule,
    pub times: TimesSchedule,
    #[serde(deserialize_with = "skip_invalid")]
    pub days: Vec<DayOfWeek>,
    pub once: String,
}

impl AlertSchedule {
    fn new(days: &[DayOfWeek]) -> Self {
        Self {
            interval: IntervalSchedule {
                enabled: false,
                minutes: 60,
                from: "09:00".into(),
                to: "18:00".into(),
            },
            times: TimesSchedule {
                enabled: false,
                list: Vec::new(),
            },
            days: days.to_vec(),
            once: String::new(),
        }
    }

    fn at_times(times: &[&str], days: &[DayOfWeek]) -> Self {
        Self {
            times: TimesSchedule {
                enabled: true,
                list: strings(times),
            },
            ..Self::new(days)
        }
    }

    fn every(minutes: u32, from: &str, to: &str) -> Self {
        Self {
            interval: IntervalSchedule {
                enabled: true,
                minutes,
                from: from.into(),
                to: to.into(),
            },
            ..Self::new(&DayOfWeek::WEEKDAYS)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlertDef {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub mode: AlertMode,
    pub color: String,
    pub title: String,
    #[serde(deserialize_with = "skip_invalid")]
    pub messages: Vec<String>,
    #[serde(deserialize_with = "skip_invalid")]
    pub emojis: Vec<String>,
    pub schedule: AlertSchedule,
}

pub const DEFAULT_ALERT_COLOR: &str = "#2f7de1";
const MEAL_COLOR: &str = "#e0912f";

fn strings(xs: &[&str]) -> Vec<String> {
    xs.iter().map(|&s| s.to_owned()).collect()
}

impl AlertDef {
    /// 新しいカスタムアラートを既定値で作る
    #[must_use]
    pub fn new_custom(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: "カスタム".into(),
            enabled: true,
            mode: AlertMode::Toast,
            color: DEFAULT_ALERT_COLOR.into(),
            title: "お知らせ {emoji}".into(),
            messages: strings(&["時間になりました。"]),
            emojis: strings(&["🔔"]),
            schedule: AlertSchedule::at_times(&["09:00"], &DayOfWeek::WEEKDAYS),
        }
    }

    fn meal(id: &str, name: &str, time: &str, enabled: bool, emojis: &[&str]) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            enabled,
            mode: AlertMode::Toast,
            color: MEAL_COLOR.into(),
            title: format!("{name}の時間です {{emoji}}"),
            messages: strings(&[
                "手を止めて、しっかり食べましょう。",
                "休憩も仕事のうち。ゆっくり味わって。",
            ]),
            emojis: strings(emojis),
            schedule: AlertSchedule::at_times(&[time], &DayOfWeek::EVERY_DAY),
        }
    }
}

/// 固定のアラートとカスタムアラート
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlertsSettings {
    pub teiji: AlertDef,
    pub stand: AlertDef,
    pub water: AlertDef,
    pub breakfast: AlertDef,
    pub lunch: AlertDef,
    pub dinner: AlertDef,
    #[serde(deserialize_with = "custom_alerts")]
    pub custom: Vec<AlertDef>,
}

impl AlertsSettings {
    /// 固定のアラート、カスタムアラートの順に並べる
    pub fn iter(&self) -> impl Iterator<Item = &AlertDef> {
        [
            &self.teiji,
            &self.stand,
            &self.water,
            &self.breakfast,
            &self.lunch,
            &self.dinner,
        ]
        .into_iter()
        .chain(&self.custom)
    }

    /// IDでアラートを探す
    #[must_use]
    pub fn find(&self, id: &str) -> Option<&AlertDef> {
        self.iter().find(|a| a.id == id)
    }
}

impl Default for AlertsSettings {
    fn default() -> Self {
        Self {
            teiji: AlertDef {
                id: "teiji".into(),
                name: "定時".into(),
                enabled: true,
                mode: AlertMode::Toast,
                color: "#7a5cd6".into(),
                title: "定時になりました {emoji}".into(),
                messages: strings(&[
                    "定時です。お疲れ様！",
                    "区切りをつけて、ゆっくりしよう。",
                    "明日の自分へひとこと残そう！",
                    "深呼吸してクールダウン。おつかれさま！",
                ]),
                emojis: strings(&["🌇", "🛀", "✨", "🍵", "😌"]),
                schedule: AlertSchedule::at_times(&["18:00"], &DayOfWeek::WEEKDAYS),
            },
            stand: AlertDef {
                id: "stand".into(),
                name: "起立".into(),
                enabled: true,
                mode: AlertMode::Toast,
                color: "#2e9e5b".into(),
                title: "立ち上がりましょう {emoji}".into(),
                messages: strings(&[
                    "座りっぱなしは30分まで。少し立って体を動かしましょう。",
                    "1〜2分歩いたり、軽くストレッチしましょう。",
                    "立ち上がって肩と腰を伸ばしましょう。",
                ]),
                emojis: strings(&["🧍", "🚶", "🤸"]),
                schedule: AlertSchedule::every(30, "09:45", "17:00"),
            },
            water: AlertDef {
                id: "water".into(),
                name: "水分補給".into(),
                enabled: true,
                mode: AlertMode::Toast,
                color: "#1f9bd1".into(),
                title: "水分補給の時間です {emoji}".into(),
                messages: strings(&[
                    "コップ1杯 (約200ml) の水を飲みましょう。",
                    "のどが渇く前に、ひと口どうぞ。",
                ]),
                emojis: strings(&["💧", "🥤", "🍵"]),
                schedule: AlertSchedule::every(60, "09:30", "18:00"),
            },
            breakfast: AlertDef::meal("breakfast", "朝食", "07:30", false, &["🍞", "🍙", "☕"]),
            lunch: AlertDef::meal("lunch", "昼食", "12:00", true, &["🍱", "🍜", "🍛"]),
            dinner: AlertDef::meal("dinner", "夕食", "19:00", false, &["🍽️", "🍲", "🍣"]),
            custom: Vec::new(),
        }
    }
}

/// カスタムアラートの配列を読み、足りない項目を補ってIDの重複をなくす
///
/// オブジェクトでない要素は捨てる。IDがなければ"custom-<位置>"、重なれば末尾に"_"を足す
fn custom_alerts<'de, D>(deserializer: D) -> Result<Vec<AlertDef>, D::Error>
where
    D: Deserializer<'de>,
{
    Vec::<Value>::deserialize(deserializer).map(normalize_custom)
}

fn normalize_custom(entries: Vec<Value>) -> Vec<AlertDef> {
    entries
        .into_iter()
        .filter(|v| v.is_object() || v.is_array())
        .enumerate()
        .fold(Vec::new(), |mut acc: Vec<AlertDef>, (index, entry)| {
            let id = unique_id(candidate_id(&entry, index), &acc);
            let patch = with_id(entry, &id);
            acc.push(overlay(&AlertDef::new_custom(id), &patch));
            acc
        })
}

fn candidate_id(entry: &Value, index: usize) -> String {
    entry
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map_or_else(|| format!("custom-{index}"), str::to_owned)
}

fn unique_id(candidate: String, taken: &[AlertDef]) -> String {
    std::iter::successors(Some(candidate), |id| Some(format!("{id}_")))
        .find(|id| taken.iter().all(|a| a.id != *id))
        .unwrap_or_default()
}

fn with_id(entry: Value, id: &str) -> Value {
    match entry {
        Value::Object(mut map) => {
            map.insert("id".into(), id.into());
            Value::Object(map)
        }
        _ => serde_json::json!({ "id": id }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn 既定では固定のアラートのidが名前と一致し_カスタムはない() {
        let a = AlertsSettings::default();
        let ids: Vec<&str> = a.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, ["teiji", "stand", "water", "breakfast", "lunch", "dinner"]);
        assert_eq!(a.custom, Vec::<AlertDef>::new());
    }

    #[test]
    fn 食事は昼食だけを有効にし_すべてトーストで通知する() {
        let a = AlertsSettings::default();
        assert_eq!(
            [a.breakfast.enabled, a.lunch.enabled, a.dinner.enabled],
            [false, true, false]
        );
        assert!(a.iter().all(|x| x.mode == AlertMode::Toast));
        assert_eq!(a.lunch.title, "昼食の時間です {emoji}");
    }

    #[test]
    fn カスタムアラートの足りない項目を補い_オブジェクト以外を除き_idの重複をなくす() {
        let out = normalize_custom(vec![
            json!({ "id": "a", "name": "A" }),
            json!(null),
            json!("x"),
            json!({ "id": "a" }),
            json!({ "name": "noid" }),
        ]);
        let ids: Vec<&str> = out.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, ["a", "a_", "custom-2"]);
        assert_eq!(out[0].name, "A");
        assert_eq!(out[1].title, AlertDef::new_custom("x").title);
    }

    #[test]
    fn 配列の要素はidだけを付けて既定値のアラートにする() {
        let out = normalize_custom(vec![json!([1, 2]), json!({ "id": "a" })]);
        assert_eq!(out, [AlertDef::new_custom("custom-0"), AlertDef::new_custom("a")]);
    }

    #[test]
    fn idでアラートを探す() {
        let a = AlertsSettings {
            custom: vec![AlertDef::new_custom("c1")],
            ..AlertsSettings::default()
        };
        assert_eq!(a.find("lunch").map(|x| x.name.as_str()), Some("昼食"));
        assert_eq!(a.find("c1").map(|x| x.id.as_str()), Some("c1"));
        assert_eq!(a.find("none"), None);
    }

    #[test]
    fn 曜日は日曜日を0として数える() {
        // 2026-10-11は日曜日
        let sunday = jiff::civil::date(2026, 10, 11);
        let days: Vec<u8> = (0..7)
            .map(|i| {
                u8::from(DayOfWeek::from(
                    sunday.checked_add(jiff::Span::new().days(i)).unwrap().weekday(),
                ))
            })
            .collect();
        assert_eq!(days, [0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(DayOfWeek::EVERY_DAY.map(u8::from), [0, 1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn 配列でないcustomは今の値のままにする() {
        let base = AlertsSettings {
            custom: vec![AlertDef::new_custom("c1")],
            ..AlertsSettings::default()
        };
        let out = overlay(&base, &json!({ "custom": "x" }));
        assert_eq!(out.custom, base.custom);
        let mut raw = serde_json::to_value(&base).unwrap();
        raw["custom"] = json!("x");
        assert!(serde_json::from_value::<AlertsSettings>(raw).is_err());
    }

    #[test]
    fn 曜日は0から6だけを受け付ける() {
        let s: AlertSchedule = overlay(&AlertSchedule::new(&[]), &json!({ "days": [0, 6, 7, 1.5, "1"] }));
        assert_eq!(s.days, [DayOfWeek::SUNDAY, DayOfWeek::SATURDAY]);
    }

    #[test]
    fn config_jsonと同じ形で書き出す() {
        let v = serde_json::to_value(AlertDef::new_custom("c")).unwrap();
        assert_eq!(v["mode"], json!("toast"));
        assert_eq!(v["schedule"]["days"], json!([1, 2, 3, 4, 5]));
        assert_eq!(v["schedule"]["once"], json!(""));
    }
}
