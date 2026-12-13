#![expect(clippy::needless_pass_by_value, reason = "Tauriのコマンドの引数の決まりに従う")]

use std::sync::Arc;

use desktick_core::config::ClockSettings;
use desktick_core::ntp::NtpStatus;
use tauri::{AppHandle, State, WebviewWindow};

use crate::state::{Shared, lock, report};
use crate::{clock, tray};

#[tauri::command]
pub(crate) fn settings_get(shared: State<'_, Arc<Shared>>) -> ClockSettings {
    lock(&shared.store).value().clone()
}

#[tauri::command]
pub(crate) fn ntp_status(shared: State<'_, Arc<Shared>>) -> NtpStatus {
    lock(&shared.ntp).status().clone()
}

/// 時計の画面が、内容の大きさを知らせる
#[tauri::command]
pub(crate) fn clock_size(window: WebviewWindow, shared: State<'_, Arc<Shared>>, width: f64, height: f64) {
    if let Err(e) = clock::fit_content(&window, &shared, width, height) {
        report("時計の大きさを変えられませんでした", e);
    }
}

/// 時計を右クリックしたとき、トレイと同じメニューを出す
#[tauri::command]
pub(crate) fn clock_menu(app: AppHandle, window: WebviewWindow) {
    if let Err(e) = tray::menu(&app).and_then(|m| window.popup_menu(&m)) {
        report("メニューを出せませんでした", e);
    }
}

#[tauri::command]
pub(crate) fn app_quit(app: AppHandle) {
    app.exit(0);
}
