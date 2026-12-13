use std::fs;
use std::path::PathBuf;

use desktick_core::toast::toast_xml;
use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::core::HSTRING;

use crate::state::report;
use crate::{PRODUCT_NAME, message};

pub(crate) const APP_USER_MODEL_ID: &str = "jp.melpwill.desktick";
const ICON: &[u8] = include_bytes!("../../../static/icon.png");

/// トーストの見出しとアイコンを、AppUserModelIDに登録する
pub(crate) fn register_app_id() -> Result<(), String> {
    let dir = std::env::var_os("APPDATA")
        .map_or_else(std::env::temp_dir, PathBuf::from)
        .join(PRODUCT_NAME);
    let icon = dir.join("toast-icon.png");
    fs::create_dir_all(&dir)
        .and_then(|()| fs::write(&icon, ICON))
        .map_err(|e| e.to_string())?;
    let key = windows_registry::CURRENT_USER
        .create(format!(r"Software\Classes\AppUserModelId\{APP_USER_MODEL_ID}"))
        .and_then(|key| {
            key.set_string("DisplayName", PRODUCT_NAME)?;
            key.set_string("IconUri", icon.to_string_lossy().as_ref())
        });
    key.map_err(|e| e.to_string())
}

fn try_show(title: &str, body: &str) -> windows::core::Result<()> {
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(toast_xml(title, body)))?;
    let toast = ToastNotification::CreateToastNotification(&doc)?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_USER_MODEL_ID))?.Show(&toast)
}

/// 音なし・OKボタン付きのトーストを出す
pub(crate) fn show(title: &str, body: &str) {
    if let Err(e) = try_show(title, body) {
        report("トーストを表示できませんでした", e);
        message::info_async(title, body);
    }
}
