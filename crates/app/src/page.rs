use url::form_urlencoded::Serializer;

/// 画面が`location.search`から読む値を、画面のスクリプトより先に渡すスクリプト
pub(crate) fn query_script<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
    let search = Serializer::for_suffix(String::from("?"), 1)
        .extend_pairs(pairs)
        .finish();
    let literal = serde_json::to_string(&search).unwrap_or_else(|_| "\"\"".to_owned());
    format!("history.replaceState(null, \"\", {literal});")
}
