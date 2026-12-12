use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::migrate::CONFIG_VERSION;
use super::overlay::overlay;
use crate::alerts::AlertsSettings;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FontSettings {
    pub family: String,
    pub weight: u16,
    pub line1_size: u16,
    pub line2_size: u16,
}

/// 色と不透明度
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColorSetting {
    pub color: String,
    pub alpha: f64,
}

/// 時計の1行目・2行目の書式
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormatSettings {
    pub line1: String,
    pub line2: String,
}

/// 時計を寄せる画面の角
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Corner {
    TopRight,
    TopLeft,
    BottomRight,
    BottomLeft,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PositionSettings {
    /// ディスプレイの番号
    pub display: i32,
    pub corner: Corner,
    pub margin_x: i32,
    pub margin_y: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NtpSettings {
    pub enabled: bool,
    pub server: String,
    pub interval_min: u32,
}

/// 更新の確認のしかた
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateMode {
    Auto,
    Notify,
    Off,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSettings {
    pub mode: UpdateMode,
    pub notify: bool,
    pub skip_version: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClockSettings {
    pub config_version: u32,
    pub font: FontSettings,
    pub foreground: ColorSetting,
    pub background: ColorSetting,
    pub shadow: bool,
    pub padding: u16,
    pub corner_radius: u16,
    pub locale: String,
    pub time_zone: String,
    pub format: FormatSettings,
    pub position: PositionSettings,
    pub always_on_top: bool,
    pub ntp: NtpSettings,
    pub alerts: AlertsSettings,
    pub update: UpdateSettings,
}

impl Default for ClockSettings {
    fn default() -> Self {
        Self {
            config_version: CONFIG_VERSION,
            font: FontSettings {
                family: "UDEV Gothic".into(),
                weight: 600,
                line1_size: 16,
                line2_size: 28,
            },
            foreground: ColorSetting {
                color: "#ffffff".into(),
                alpha: 1.0,
            },
            background: ColorSetting {
                color: "#000000".into(),
                alpha: 0.2,
            },
            shadow: true,
            padding: 0,
            corner_radius: 8,
            locale: "en-US".into(),
            time_zone: String::new(),
            format: FormatSettings {
                line1: "YYYY-MM-DD (week)".into(),
                line2: "HH:mm:ss".into(),
            },
            position: PositionSettings {
                display: -1,
                corner: Corner::TopRight,
                margin_x: 12,
                margin_y: 12,
            },
            always_on_top: true,
            ntp: NtpSettings {
                enabled: true,
                server: "ntp.nict.jp".into(),
                interval_min: 60,
            },
            alerts: AlertsSettings::default(),
            update: UpdateSettings {
                mode: UpdateMode::Notify,
                notify: true,
                skip_version: String::new(),
            },
        }
    }
}

impl ClockSettings {
    /// 今の版の形に変換済みのconfig.jsonの中身から設定を作る
    ///
    /// 足りない項目や型の合わない項目は既定値にする
    #[must_use]
    pub fn from_config(raw: &Value) -> Self {
        Self::default().with_patch(raw)
    }

    /// 設定の一部を変えた新しい設定を返す
    ///
    /// 型の合わない項目は今の値のままにする
    #[must_use]
    pub fn with_patch(&self, patch: &Value) -> Self {
        Self {
            config_version: CONFIG_VERSION,
            ..overlay(self, patch)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn オブジェクト以外からは既定値を作る() {
        assert_eq!(
            ClockSettings::from_config(&json!(null)),
            ClockSettings::default()
        );
        assert_eq!(
            ClockSettings::from_config(&json!([1, 2])),
            ClockSettings::default()
        );
    }

    #[test]
    fn 一部だけの設定を既定値に重ねる() {
        let s =
            ClockSettings::from_config(&json!({ "locale": "ja-JP", "font": { "line1Size": 20 } }));
        assert_eq!(s.locale, "ja-JP");
        assert_eq!(
            s.font,
            FontSettings {
                line1_size: 20,
                ..ClockSettings::default().font
            }
        );
    }

    #[test]
    fn カスタムアラートを正規化する() {
        let s =
            ClockSettings::from_config(&json!({ "alerts": { "custom": [{ "name": "会議" }] } }));
        assert_eq!(s.alerts.custom.len(), 1);
        assert_eq!(s.alerts.custom[0].id, "custom-0");
        assert_eq!(s.alerts.custom[0].name, "会議");
    }

    #[test]
    fn 更新の方法が不正なら既定値にし_正しければそのままにする() {
        let bad = ClockSettings::from_config(&json!({ "update": { "mode": "x" } }));
        assert_eq!(bad.update, ClockSettings::default().update);
        let ok = ClockSettings::from_config(
            &json!({ "update": { "mode": "off", "notify": false, "skipVersion": "1.2.3" } }),
        );
        assert_eq!(
            ok.update,
            UpdateSettings {
                mode: UpdateMode::Off,
                notify: false,
                skip_version: "1.2.3".into()
            }
        );
    }

    #[test]
    fn 変更では型の合わない項目を今の値のままにする() {
        let now = ClockSettings::from_config(&json!({ "padding": 4 }));
        let next = now.with_patch(&json!({ "padding": -1, "shadow": false }));
        assert_eq!(next.padding, 4);
        assert!(!next.shadow);
    }

    #[test]
    fn 版は常に今の版にする() {
        let s = ClockSettings::from_config(&json!({ "configVersion": 9 }));
        assert_eq!(s.config_version, CONFIG_VERSION);
    }

    #[test]
    fn config_jsonと同じキーで書き出す() {
        let v = serde_json::to_value(ClockSettings::default()).unwrap();
        let keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "alerts",
                "alwaysOnTop",
                "background",
                "configVersion",
                "cornerRadius",
                "font",
                "foreground",
                "format",
                "locale",
                "ntp",
                "padding",
                "position",
                "shadow",
                "timeZone",
                "update",
            ]
        );
        assert_eq!(v["position"]["corner"], json!("top-right"));
        assert_eq!(v["font"]["line1Size"], json!(16));
        assert_eq!(v["position"]["marginX"], json!(12));
    }
}
