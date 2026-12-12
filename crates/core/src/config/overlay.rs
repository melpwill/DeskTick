use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use serde_path_to_error::Segment;

use super::merge::merge;

/// `patch`を`base`に重ねて`T`として読む
///
/// 型に合わない項目は`base`の値に戻して読み直す。それでも読めなければ`base`を返す。
#[must_use]
pub(crate) fn overlay<T>(base: &T, patch: &Value) -> T
where
    T: Serialize + DeserializeOwned + Clone,
{
    serde_json::to_value(base)
        .ok()
        .and_then(|base_value| repair(merge(&base_value, patch), &base_value, &failed_path::<T>))
        .and_then(|repaired| serde_json::from_value(repaired).ok())
        .unwrap_or_else(|| base.clone())
}

/// `T`として読めなかった項目の位置（読めればNone）
fn failed_path<T: DeserializeOwned>(value: &Value) -> Option<Vec<Segment>> {
    serde_path_to_error::deserialize::<_, T>(value)
        .err()
        .map(|e| e.path().iter().cloned().collect())
}

/// 読めるようになるまで、読めない項目を`base`の値に戻す（戻しても読めなければNone）
///
/// 型ごとに複製されないよう、型に依存する読み取りは`failed_path`で受け取る。
fn repair(mut merged: Value, base: &Value, failed_path: &dyn Fn(&Value) -> Option<Vec<Segment>>) -> Option<Value> {
    // 戻すたびに`base`と違う箇所が必ず減り、減らなければrevertがfalseを返すので、必ず終わる
    while let Some(path) = failed_path(&merged) {
        if !revert(&mut merged, base, &path) {
            return None;
        }
    }
    Some(merged)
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
    Vec::<Value>::deserialize(deserializer).map(|items| {
        items
            .into_iter()
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect()
    })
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
        let out = overlay(&base(), &json!({ "name": "b", "inner": { "size": 20, "mode": "off" } }));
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

    #[test]
    fn 要素を除く読み方でも配列でなければエラーにする() {
        let raw = json!({ "name": "a", "inner": { "size": 1, "mode": "on" }, "days": "x" });
        assert!(serde_json::from_value::<Sample>(raw).is_err());
    }

    /// 数字を文字列として書き出すが、読むときは数字しか受け付けない（基準の値そのものが読めない）
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Unreadable {
        #[serde(serialize_with = "as_string")]
        n: u8,
    }

    #[expect(clippy::trivially_copy_pass_by_ref, reason = "serdeのserialize_withは参照で渡す")]
    fn as_string<S: serde::Serializer>(n: &u8, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&n.to_string())
    }

    /// 書き出そうとすると必ず失敗する
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Unwritable {
        #[serde(serialize_with = "fail")]
        n: u8,
    }

    #[expect(clippy::trivially_copy_pass_by_ref, reason = "serdeのserialize_withは参照で渡す")]
    fn fail<S: serde::Serializer>(_: &u8, _: S) -> Result<S::Ok, S::Error> {
        Err(serde::ser::Error::custom("書き出せない"))
    }

    #[test]
    fn 基準の値に戻しても読めなければ基準の値を返す() {
        let base = Unreadable { n: 1 };
        assert_eq!(overlay(&base, &json!({ "n": "2" })), base);
    }

    #[test]
    fn 基準の値をjsonにできなければ基準の値を返す() {
        let base = Unwritable { n: 1 };
        assert_eq!(overlay(&base, &json!({ "n": 2 })), base);
    }
}
