//! config.jsonの文字列と設定の変換

use super::migrate::{MigrationOutcome, migrate};
use super::settings::ClockSettings;

pub const CONFIG_NAME: &str = "config.json";
/// 版を変換する前のconfig.jsonを残すときに付ける接尾辞
pub const BACKUP_SUFFIX: &str = ".bak";

const BOM: char = '\u{feff}';

/// config.jsonを読んだ結果
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedConfig {
    pub settings: ClockSettings,
    pub outcome: MigrationOutcome,
}

impl ParsedConfig {
    /// このアプリより新しい版で書かれていて、上書きしてはいけないか
    #[must_use]
    pub const fn is_read_only(&self) -> bool {
        matches!(self.outcome, MigrationOutcome::TooNew { .. })
    }

    /// 古い版から変換したので、変換前の内容を残してから書き直すべきか
    #[must_use]
    pub const fn needs_backup(&self) -> bool {
        matches!(self.outcome, MigrationOutcome::Upgraded { .. })
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("config.jsonをJSONとして読めません: {0}")]
    Parse(#[source] serde_json::Error),
    #[error("設定をJSONにできません: {0}")]
    Serialize(#[source] serde_json::Error),
}

/// config.jsonの内容を読み、今の版の形に変換してから設定にする
///
/// # Errors
///
/// JSONとして読めなければ[`ConfigError::Parse`]を返す
pub fn parse_config(text: &str) -> Result<ParsedConfig, ConfigError> {
    let raw =
        serde_json::from_str(text.strip_prefix(BOM).unwrap_or(text)).map_err(ConfigError::Parse)?;
    let migrated = migrate(raw);
    Ok(ParsedConfig {
        settings: ClockSettings::from_config(&migrated.raw),
        outcome: migrated.outcome,
    })
}

/// 設定をconfig.jsonに書く内容にする
///
/// # Errors
///
/// JSONにできなければ[`ConfigError::Serialize`]を返す
pub fn serialize_config(settings: &ClockSettings) -> Result<String, ConfigError> {
    serde_json::to_string_pretty(settings)
        .map(|json| json + "\n")
        .map_err(ConfigError::Serialize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 先頭のbomを無視して読む() {
        let parsed = parse_config("\u{feff}{\"locale\":\"ja-JP\"}").unwrap();
        assert_eq!(parsed.settings.locale, "ja-JP");
        assert_eq!(parsed.outcome, MigrationOutcome::Current);
    }

    #[test]
    fn json_でなければエラーにする() {
        assert!(matches!(parse_config("{"), Err(ConfigError::Parse(_))));
    }

    #[test]
    fn 新しい版のファイルは上書きしない() {
        let parsed = parse_config("{\"configVersion\":99,\"locale\":\"ja-JP\"}").unwrap();
        assert!(parsed.is_read_only());
        assert!(!parsed.needs_backup());
        assert_eq!(parsed.settings.locale, "ja-JP");
    }

    #[test]
    fn 書き出した内容を読み直すと同じ設定になる() {
        let settings = ClockSettings::from_config(&serde_json::json!({
            "locale": "ja-JP",
            "alerts": { "custom": [{ "name": "会議" }] }
        }));
        let text = serialize_config(&settings).unwrap();
        assert!(text.ends_with("}\n"));
        assert!(text.contains("\n  \"configVersion\": 1,"));
        assert_eq!(parse_config(&text).unwrap().settings, settings);
    }
}
