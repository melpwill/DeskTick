use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Bool,
    Number,
    String,
    Object,
}

const fn kind(v: &Value) -> Kind {
    match v {
        Value::Bool(_) => Kind::Bool,
        Value::Number(_) => Kind::Number,
        Value::String(_) => Kind::String,
        Value::Null | Value::Array(_) | Value::Object(_) => Kind::Object,
    }
}

/// `base`にあるキーのうち、種類が同じ値だけを`patch`から取り込む
///
/// - `patch`がオブジェクトでなければ`base`をそのまま返す
/// - `base`にないキーは捨てる
/// - 配列は丸ごと置き換え、`base`の先頭の要素と種類が同じ要素だけを残す
#[must_use]
pub(super) fn merge(base: &Value, patch: &Value) -> Value {
    match (base, patch) {
        (Value::Object(b), Value::Object(p)) => Value::Object(
            b.iter()
                .map(|(key, bv)| {
                    let merged = p.get(key).map_or_else(|| bv.clone(), |pv| merge_value(bv, pv));
                    (key.clone(), merged)
                })
                .collect(),
        ),
        _ => base.clone(),
    }
}

fn merge_value(base: &Value, patch: &Value) -> Value {
    match base {
        Value::Array(b) => merge_array(b, patch),
        Value::Object(_) => merge(base, patch),
        _ if kind(base) == kind(patch) => patch.clone(),
        _ => base.clone(),
    }
}

fn merge_array(base: &[Value], patch: &Value) -> Value {
    let Value::Array(items) = patch else {
        return Value::Array(base.to_vec());
    };
    let same_kind = |x: &&Value| base.first().is_none_or(|first| kind(first) == kind(x));
    Value::Array(items.iter().filter(same_kind).cloned().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn base() -> Value {
        json!({
            "n": 1, "s": "a", "b": true,
            "nested": { "x": 1, "y": "y" },
            "list": ["a"], "nums": [1], "empty": []
        })
    }

    #[test]
    fn パッチがオブジェクトでなければ既定値を返す() {
        assert_eq!(merge(&base(), &json!("nope")), base());
        assert_eq!(merge(&base(), &json!(null)), base());
    }

    #[test]
    fn 既知のキーは同じ種類の値だけで上書きし_それ以外は無視する() {
        let out = merge(
            &base(),
            &json!({ "n": 2, "s": 3, "b": "true", "unknown": 1, "nested": { "x": 5, "y": 6 } }),
        );
        let mut expected = base();
        expected["n"] = json!(2);
        expected["nested"]["x"] = json!(5);
        assert_eq!(out, expected);
    }

    #[test]
    fn nullや配列やオブジェクトでは値を上書きしない() {
        let out = merge(&base(), &json!({ "n": null, "s": [1], "b": { "x": 1 } }));
        assert_eq!(out, base());
    }

    #[test]
    fn 配列は丸ごと置き換え_既定値と同じ種類の要素だけを残す() {
        let out = merge(&base(), &json!({ "list": ["b", 1, "c"], "nums": [2, "3"] }));
        assert_eq!(out["list"], json!(["b", "c"]));
        assert_eq!(out["nums"], json!([2]));
    }

    #[test]
    fn 配列のキーに配列以外の値が来たら無視する() {
        assert_eq!(merge(&base(), &json!({ "list": "x" }))["list"], json!(["a"]));
    }

    #[test]
    fn 既定値が空配列なら何でも受け付ける() {
        let items = json!([1, "a", { "z": 1 }]);
        assert_eq!(merge(&base(), &json!({ "empty": items }))["empty"], items);
    }
}
