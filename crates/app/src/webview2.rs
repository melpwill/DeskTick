use std::process::Command;

use rfd::MessageLevel;

use crate::message;

const RUNTIME_PAGE: &str = "https://developer.microsoft.com/microsoft-edge/webview2/";

/// WebView2ランタイムが入っているか。入っていなければ、入手先を案内する
///
/// Tauriと同じ判定を、Tauriより先に行う
pub(crate) fn ensure_installed() -> bool {
    if tauri::webview_version().is_ok() {
        return true;
    }
    let chosen = message::ask(
        MessageLevel::Error,
        message::text(
            "DeskTickの表示に使うMicrosoft Edge WebView2ランタイムが入っていません。",
            "ダウンロードページから入れてから、DeskTickを起動し直してください。",
        ),
        &["ダウンロードページを開く", "閉じる"],
    );
    if chosen == Some(0)
        && let Err(e) = Command::new("explorer").arg(RUNTIME_PAGE).spawn()
    {
        message::error("ダウンロードページを開けませんでした", e);
    }
    false
}
