use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use serde_path_to_error::Segment;

use super::merge::merge;

const MAX_REPAIRS: usize = 256;

/// `patch`を`base`に重ねて`T`として読む
///
/// 型に合わない項目は`base`の値に戻して読み直す。それでも読めなければ`base`を返す。
#[must_use]
pub(crate) fn overlay<T>(base: &T, patch: &Value) -> T
where
    T: Serialize + DeserializeOwned + Clone,
{
    let Ok(base_value) = serde_json::to_value(base) else {
        return base.clone();
    };
    let mut merged = merge(&base_value, patch);
    for _ in 0..MAX_REPAIRS {
        let failed_at = match serde_path_to_error::deserialize::<_, T>(&merged) {
            Ok(parsed) => return parsed,
            Err(e) => e.path().iter().cloned().collect::<Vec<_>>(),
        };
        if !revert(&mut merged, &base_value, &failed_at) {
            break;
        }
    }
    base.clone()
}

/// `path`の位置の値を、`base`の同じ位置の値に戻す
///
/// オブジェクトのキーをたどれるところまでたどり、そこで戻す
/// 戻しても変わらなければfalseを返す
fn revert(merged: &mut Value, base: &Value, path: &[Segment]) -> bool {
    if let [Segment::Map { key }, rest @ ..] = path
        && let (Some(m), Some(b)) = (merged.get_mut(key.as_str()), base.get(key.as_str()))
    {
        return revert(m, b, rest);
    }
    if merged == base {
        return false;
    }
    *merged = base.clone();
    true
}

/// 配列のうち、型に合う要素だけを残して読む
///
/// # Errors
///
/// 配列でなければエラーを返す
pub(crate) fn skip_invalid<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let items = Vec::<Value>::deserialize(deserializer)?;
    Ok(items
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    enum Mode {
        On,
        Off,
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Inner {
        size: u16,
        mode: Mode,
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Sample {
        name: String,
        inner: Inner,
        #[serde(deserialize_with = "skip_invalid")]
        days: Vec<u8>,
    }

    fn base() -> Sample {
        Sample {
            name: "a".into(),
            inner: Inner {
                size: 10,
                mode: Mode::On,
            },
            days: vec![1, 2],
        }
    }

    #[test]
    fn 型に合う値は取り込む() {
        let out = overlay(
            &base(),
            &json!({ "name": "b", "inner": { "size": 20, "mode": "off" } }),
        );
        assert_eq!(out.name, "b");
        assert_eq!(
            out.inner,
            Inner {
                size: 20,
                mode: Mode::Off
            }
        );
    }

    #[test]
    fn 範囲外や小数や未知の列挙値は_その項目だけ戻す() {
        let out = overlay(
            &base(),
            &json!({ "name": "b", "inner": { "size": 70000, "mode": "x" } }),
        );
        assert_eq!(out.name, "b");
        assert_eq!(out.inner, base().inner);
        let out = overlay(&base(), &json!({ "inner": { "size": 1.5, "mode": "off" } }));
        assert_eq!(
            out.inner,
            Inner {
                size: 10,
                mode: Mode::Off
            }
        );
    }

    #[test]
    fn 配列は型に合わない要素だけを除く() {
        let out = overlay(&base(), &json!({ "days": [3, 300, -1, 4] }));
        assert_eq!(out.days, vec![3, 4]);
    }
}
