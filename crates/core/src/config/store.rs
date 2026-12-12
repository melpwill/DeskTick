use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::file::{BACKUP_SUFFIX, ConfigError, ParsedConfig, parse_config, serialize_config};
use super::settings::ClockSettings;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("config.jsonを保存できませんでした: {0}")]
    Io(#[from] io::Error),
    #[error(transparent)]
    Config(#[from] ConfigError),
}

/// config.jsonの読み書き
///
/// 変更はすぐには書かず、[`ConfigStore::save`]でまとめて書く
#[derive(Debug)]
pub struct ConfigStore {
    path: PathBuf,
    value: ClockSettings,
    read_only: bool,
    dirty: bool,
    backup: Option<String>,
    last_written: Option<String>,
}

fn backup_path(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(BACKUP_SUFFIX);
    p.into()
}

impl ConfigStore {
    /// config.jsonを読む
    ///
    /// なければ既定値で作り、古い版なら変換前の内容を残してから書き直す
    /// JSONとして読めなければ既定値を使い、ファイルはそのままにする
    #[must_use]
    pub fn open(path: PathBuf) -> Self {
        let text = fs::read_to_string(&path).ok();
        let parsed = text.as_deref().and_then(|t| parse_config(t).ok());
        let backup = parsed.as_ref().filter(|p| p.needs_backup()).and(text);
        let missing = !path.exists();
        Self {
            read_only: parsed.as_ref().is_some_and(ParsedConfig::is_read_only),
            value: parsed.map_or_else(ClockSettings::default, |p| p.settings),
            dirty: missing || backup.is_some(),
            backup,
            last_written: None,
            path,
        }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    #[must_use]
    pub const fn value(&self) -> &ClockSettings {
        &self.value
    }

    #[must_use]
    pub const fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// 保存待ちの変更があるか
    #[must_use]
    pub const fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn update(&mut self, patch: &Value) {
        self.value = self.value.with_patch(patch);
        self.dirty = true;
    }

    pub fn reset(&mut self) {
        self.value = ClockSettings::default();
        self.dirty = true;
    }

    /// 保存待ちの変更を書く
    ///
    /// # Errors
    ///
    /// 書き込みに失敗するとエラーを返す。変換前の内容を残せなければ、config.jsonも上書きしない
    pub fn save(&mut self) -> Result<(), StoreError> {
        if self.read_only || !self.dirty {
            return Ok(());
        }
        let text = self
            .backup
            .as_ref()
            .map_or(Ok(()), |original| fs::write(backup_path(&self.path), original))
            .map_err(StoreError::from)
            .and_then(|()| serialize_config(&self.value).map_err(StoreError::from))
            .and_then(|text| fs::write(&self.path, &text).map(|()| text).map_err(StoreError::from))?;
        self.backup = None;
        self.last_written = Some(text);
        self.dirty = false;
        Ok(())
    }

    /// 手で編集されたconfig.jsonを読み直す。読み直したら変更前の設定を返す
    ///
    /// 自分で書いた内容や、JSONとして読めない内容なら読み直さない
    pub fn reload(&mut self) -> Option<ClockSettings> {
        let text = fs::read_to_string(&self.path)
            .ok()
            .filter(|t| self.last_written.as_ref() != Some(t))?;
        let parsed = parse_config(&text).ok()?;
        self.read_only = parsed.is_read_only();
        Some(std::mem::replace(&mut self.value, parsed.settings))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        (dir, path)
    }

    #[test]
    fn なければ既定値で作る() {
        let (_dir, path) = temp();
        let mut store = ConfigStore::open(path.clone());
        assert_eq!(store.value(), &ClockSettings::default());
        assert!(store.is_dirty());
        store.save().unwrap();
        assert!(!store.is_dirty());
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            serialize_config(store.value()).unwrap()
        );
        assert_eq!(store.path(), path);
    }

    #[test]
    fn 変更をまとめて書き_変更がなければ書かない() {
        let (_dir, path) = temp();
        fs::write(&path, r#"{"locale":"ja-JP"}"#).unwrap();
        let mut store = ConfigStore::open(path.clone());
        assert_eq!(store.value().locale, "ja-JP");
        assert!(!store.is_dirty());
        store.save().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), r#"{"locale":"ja-JP"}"#);
        store.update(&json!({ "shadow": false }));
        store.save().unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains("\"shadow\": false"));
        store.reset();
        assert_eq!(store.value(), &ClockSettings::default());
        assert!(store.is_dirty());
    }

    #[test]
    fn 新しい版のファイルは上書きしない() {
        let (_dir, path) = temp();
        let original = r#"{"configVersion":99,"locale":"ja-JP"}"#;
        fs::write(&path, original).unwrap();
        let mut store = ConfigStore::open(path.clone());
        assert!(store.is_read_only());
        store.update(&json!({ "shadow": false }));
        store.save().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
    }

    #[test]
    fn 変換前の内容を残してから書き直す() {
        let (_dir, path) = temp();
        fs::write(&path, "{}").unwrap();
        let mut store = ConfigStore::open(path.clone());
        store.backup = Some("old".into());
        store.dirty = true;
        store.save().unwrap();
        assert_eq!(fs::read_to_string(backup_path(&path)).unwrap(), "old");
        assert_eq!(store.backup, None);
    }

    #[test]
    fn 書けなければエラーにし_保存待ちのままにする() {
        let (dir, _) = temp();
        let mut store = ConfigStore::open(dir.path().join("missing").join("config.json"));
        assert!(matches!(store.save(), Err(StoreError::Io(_))));
        assert!(store.is_dirty());
    }

    #[test]
    fn 読めないjsonなら既定値を使い_ファイルは残す() {
        let (_dir, path) = temp();
        fs::write(&path, "{").unwrap();
        let store = ConfigStore::open(path.clone());
        assert_eq!(store.value(), &ClockSettings::default());
        assert!(!store.is_dirty());
    }

    #[test]
    fn 手で編集された内容だけを読み直す() {
        let (_dir, path) = temp();
        let mut store = ConfigStore::open(path.clone());
        store.save().unwrap();
        assert_eq!(store.reload(), None, "自分で書いた内容");
        fs::write(&path, r#"{"locale":"ja-JP"}"#).unwrap();
        assert_eq!(store.reload(), Some(ClockSettings::default()));
        assert_eq!(store.value().locale, "ja-JP");
        fs::write(&path, "{").unwrap();
        assert_eq!(store.reload(), None, "読めないJSON");
        fs::write(&path, r#"{"configVersion":99}"#).unwrap();
        assert!(store.reload().is_some());
        assert!(store.is_read_only());
        fs::remove_file(&path).unwrap();
        assert_eq!(store.reload(), None, "消された");
    }
}
