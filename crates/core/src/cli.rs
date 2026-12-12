pub const DEFAULT_SETTINGS_TAB: &str = "display";
const SETTINGS_FLAG: &str = "--settings";

/// "--settings"または"--settings=<タブ>"があれば、開く設定画面のタブを返す
#[must_use]
pub fn settings_tab<I, S>(args: I) -> Option<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    args.into_iter().find_map(|arg| tab_of(arg.as_ref()))
}

fn tab_of(arg: &str) -> Option<String> {
    let rest = arg.strip_prefix(SETTINGS_FLAG)?;
    match rest.strip_prefix('=') {
        Some(tab) => Some(tab.to_owned()),
        None => rest.is_empty().then(|| DEFAULT_SETTINGS_TAB.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 設定画面を開く指定を読む() {
        assert_eq!(settings_tab(["app.exe", "--settings"]), Some("display".into()));
        assert_eq!(settings_tab(["--settings=alerts"]), Some("alerts".into()));
        assert_eq!(settings_tab(["--settings="]), Some(String::new()));
    }

    #[test]
    fn 似た別の指定や指定なしは無視する() {
        assert_eq!(settings_tab(["--settingsx", "--other"]), None);
        assert_eq!(settings_tab(vec!["--other".to_owned()]), None);
    }
}
