use serde_json::{Map, Value};

pub const CONFIG_VERSION: u32 = 1;

/// ある版の設定を、次の版の形に変える
pub(super) type Migration = fn(Map<String, Value>) -> Map<String, Value>;

/// `(n, f)`の`f`は、版nの設定を版n+1の形に変える
const MIGRATIONS: &[(u32, Migration)] = &[];

/// 版の変換の結果
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MigrationOutcome {
    Current,
    Upgraded { from: u32 },
    TooNew { from: u32 },
}

/// 版を変換した設定のJSON
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Migrated {
    pub(super) raw: Value,
    pub(super) outcome: MigrationOutcome,
}

/// 設定のJSONから版を読む
#[must_use]
pub(super) fn version_of(raw: &Value) -> u32 {
    raw.get("configVersion")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .filter(|&v| v >= 1)
        .unwrap_or(1)
}

/// 設定のJSONを今の版の形に変える
#[must_use]
pub(super) fn migrate(raw: Value) -> Migrated {
    migrate_with(raw, CONFIG_VERSION, MIGRATIONS)
}

fn migrate_with(raw: Value, current: u32, migrations: &[(u32, Migration)]) -> Migrated {
    let from = version_of(&raw);
    match raw {
        raw if from > current => Migrated {
            raw,
            outcome: MigrationOutcome::TooNew { from },
        },
        Value::Object(map) if from < current => {
            let mut upgraded = (from..current).fold(map, |m, v| match migrations.iter().find(|(n, _)| *n == v) {
                Some((_, step)) => step(m),
                None => m,
            });
            upgraded.insert("configVersion".into(), current.into());
            Migrated {
                raw: Value::Object(upgraded),
                outcome: MigrationOutcome::Upgraded { from },
            }
        }
        raw => Migrated {
            raw,
            outcome: MigrationOutcome::Current,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rename_old_key(mut m: Map<String, Value>) -> Map<String, Value> {
        let v = m.remove("old").unwrap_or_default();
        m.insert("new".into(), v);
        m
    }

    fn add_flag(mut m: Map<String, Value>) -> Map<String, Value> {
        m.insert("flag".into(), true.into());
        m
    }

    const STEPS: &[(u32, Migration)] = &[(1, rename_old_key), (2, add_flag)];

    #[test]
    fn 版がなければ1とみなす() {
        assert_eq!(version_of(&json!({})), 1);
        assert_eq!(version_of(&json!({ "configVersion": 0 })), 1);
        assert_eq!(version_of(&json!({ "configVersion": "2" })), 1);
        assert_eq!(version_of(&json!({ "configVersion": 3 })), 3);
    }

    #[test]
    fn 古い版から順に変換する() {
        let out = migrate_with(json!({ "old": 5 }), 3, STEPS);
        assert_eq!(out.raw, json!({ "new": 5, "flag": true, "configVersion": 3 }));
        assert_eq!(out.outcome, MigrationOutcome::Upgraded { from: 1 });
    }

    #[test]
    fn 変換のない版は形を変えずに次の版にする() {
        let out = migrate_with(json!({ "x": 1 }), 3, &[(2, add_flag)]);
        assert_eq!(out.raw, json!({ "x": 1, "flag": true, "configVersion": 3 }));
    }

    #[test]
    fn 新しい版はそのまま返す() {
        let raw = json!({ "configVersion": 9, "x": 1 });
        let out = migrate_with(raw.clone(), 3, STEPS);
        assert_eq!(out.raw, raw);
        assert_eq!(out.outcome, MigrationOutcome::TooNew { from: 9 });
    }

    #[test]
    fn 今の版やオブジェクトでないものは変換しない() {
        let out = migrate_with(json!({ "configVersion": 3 }), 3, STEPS);
        assert_eq!(out.outcome, MigrationOutcome::Current);
        let out = migrate_with(json!([1]), 3, STEPS);
        assert_eq!(out.outcome, MigrationOutcome::Current);
    }
}
