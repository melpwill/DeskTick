use std::path::Path;

use serde::Serialize;
use windows_registry::CURRENT_USER;

use crate::toast::APP_USER_MODEL_ID;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

const VALUE_NAME: &str = APP_USER_MODEL_ID;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct AutoStartInfo {
    supported: bool,
    enabled: bool,
    path: String,
}

fn command(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

fn is_registered(exe: &Path) -> bool {
    CURRENT_USER
        .open(RUN_KEY)
        .and_then(|key| key.get_string(VALUE_NAME))
        .is_ok_and(|value| value.eq_ignore_ascii_case(&command(exe)))
}

pub(crate) fn info(exe: Option<&Path>) -> AutoStartInfo {
    AutoStartInfo {
        supported: exe.is_some(),
        enabled: exe.is_some_and(is_registered),
        path: exe.map(|e| e.display().to_string()).unwrap_or_default(),
    }
}

pub(crate) fn set(exe: &Path, enabled: bool) -> windows_registry::Result<()> {
    let key = CURRENT_USER.create(RUN_KEY)?;
    match (enabled, is_registered(exe)) {
        (true, _) => key.set_string(VALUE_NAME, command(exe)),
        (false, true) => key.remove_value(VALUE_NAME),
        (false, false) => Ok(()),
    }
}
