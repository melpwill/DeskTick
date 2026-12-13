#![expect(clippy::needless_pass_by_value, reason = "Tauriのコマンドの引数の決まりに従う")]

use std::sync::Arc;
use std::thread;

use desktick_core::config::ClockSettings;
use desktick_core::net::BlockingHttpClient;
use desktick_core::ntp::NtpStatus;
use desktick_core::placement::DisplayInfo;
use desktick_core::release_notes::ReleaseNotesResult;
use desktick_core::update::{GitHubPolicy, UpdateStatus};
use jiff::Timestamp;
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_plugin_opener::OpenerExt;

use crate::autostart::{self, AutoStartInfo};
use crate::state::{Shared, lock, report};
use crate::update::{self, UpdateCommand};
use crate::{PRODUCT_NAME, alerts, clock, dialogs, fonts, message, ntp, screen, settings, settings_window, tray};

/// 通信などで待つ処理を、メインスレッドとTauriの非同期ランタイムの外で動かす
async fn blocking<T: Send + 'static>(
    app: AppHandle,
    f: impl FnOnce(&AppHandle, &Shared) -> T + Send + 'static,
) -> Result<T, String> {
    let run = move || f(&app, &Arc::clone(&app.state::<Arc<Shared>>()));
    tauri::async_runtime::spawn_blocking(move || thread::spawn(run).join())
        .await
        .map_err(|e| e.to_string())?
        .map_err(|_| "処理を完了できませんでした".to_owned())
}

#[tauri::command]
pub(crate) fn settings_get(shared: State<'_, Arc<Shared>>) -> ClockSettings {
    lock(&shared.store).value().clone()
}

#[tauri::command]
pub(crate) fn settings_update(app: AppHandle, patch: Value) {
    settings::update(&app, &patch);
}

#[tauri::command]
pub(crate) fn settings_reset(app: AppHandle) -> ClockSettings {
    settings::reset(&app)
}

#[tauri::command]
pub(crate) fn clock_size(window: WebviewWindow, shared: State<'_, Arc<Shared>>, width: f64, height: f64) {
    if let Err(e) = clock::fit_content(&window, &shared, width, height) {
        report("時計の大きさを変えられませんでした", e);
    }
}

#[tauri::command]
pub(crate) fn clock_reset_position(app: AppHandle) {
    clock::reset_position(&app);
}

/// 時計を右クリックしたとき、トレイと同じメニューを出す
#[tauri::command]
pub(crate) fn clock_menu(app: AppHandle, window: WebviewWindow) {
    if let Err(e) = tray::menu(&app).and_then(|m| window.popup_menu(&m)) {
        report("メニューを出せませんでした", e);
    }
}

#[tauri::command]
pub(crate) fn alert_dialog_size(window: WebviewWindow, width: f64, height: f64) {
    dialogs::fit_content(&window, width, height);
}

/// 画面のwindow.close()をWebView2に任せると、ウィンドウが残って真っ白になるため、Rustで閉じる
#[tauri::command]
pub(crate) fn window_close(window: WebviewWindow) {
    if let Err(e) = window.close() {
        report("ウィンドウを閉じられませんでした", e);
    }
}

#[tauri::command]
pub(crate) async fn alert_test(app: AppHandle, id: String) -> Result<(), String> {
    blocking(app, move |app, shared| {
        let alert = lock(&shared.store).value().alerts.find(&id).cloned();
        if let Some(a) = alert {
            alerts::notify(app, &a);
        }
    })
    .await
}

#[tauri::command]
pub(crate) fn ntp_status(shared: State<'_, Arc<Shared>>) -> NtpStatus {
    lock(&shared.ntp).status().clone()
}

#[tauri::command]
pub(crate) async fn ntp_sync(app: AppHandle) -> Result<NtpStatus, String> {
    blocking(app, ntp::sync_now).await
}

#[tauri::command]
pub(crate) async fn fonts_list(app: AppHandle) -> Result<Vec<String>, String> {
    blocking(app, |_, _| fonts::list()).await
}

#[tauri::command]
pub(crate) fn displays_list(app: AppHandle) -> Vec<DisplayInfo> {
    screen::displays(&app)
}

#[tauri::command]
pub(crate) fn autostart_get(shared: State<'_, Arc<Shared>>) -> AutoStartInfo {
    autostart::info(shared.paths.exe.as_deref())
}

#[tauri::command]
pub(crate) fn autostart_set(shared: State<'_, Arc<Shared>>, enabled: bool) -> AutoStartInfo {
    let exe = shared.paths.exe.as_deref();
    if let Some(Err(e)) = exe.map(|e| autostart::set(e, enabled)) {
        message::error_async("自動起動を切り替えられませんでした", e);
    }
    autostart::info(exe)
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct RuntimeVersion {
    name: &'static str,
    version: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AppInfo {
    product_name: &'static str,
    version: &'static str,
    runtimes: Vec<RuntimeVersion>,
    settings_path: String,
    exe_path: String,
}

#[tauri::command]
pub(crate) fn app_info(shared: State<'_, Arc<Shared>>) -> AppInfo {
    AppInfo {
        product_name: PRODUCT_NAME,
        version: env!("CARGO_PKG_VERSION"),
        runtimes: vec![
            RuntimeVersion {
                name: "WebView2",
                version: tauri::webview_version().unwrap_or_default(),
            },
            RuntimeVersion {
                name: "Tauri",
                version: tauri::VERSION.to_owned(),
            },
        ],
        settings_path: shared.paths.config.display().to_string(),
        exe_path: shared
            .paths
            .exe
            .as_deref()
            .map(|e| e.display().to_string())
            .unwrap_or_default(),
    }
}

#[tauri::command]
pub(crate) fn open_settings_folder(app: AppHandle, shared: State<'_, Arc<Shared>>) {
    let path = {
        let mut store = lock(&shared.store);
        if let Err(e) = store.save() {
            message::save_failed(e);
        }
        store.path().to_path_buf()
    };
    if let Err(e) = app.opener().reveal_item_in_dir(path) {
        message::error_async("設定のフォルダーを開けませんでした", e);
    }
}

#[tauri::command]
pub(crate) async fn open_licenses(app: AppHandle) {
    settings_window::open_licenses(&app);
}

#[tauri::command]
pub(crate) fn update_status(shared: State<'_, Arc<Shared>>) -> UpdateStatus {
    lock(&shared.update).clone()
}

#[tauri::command]
pub(crate) async fn update_check(app: AppHandle) -> Result<UpdateStatus, String> {
    blocking(app, |_, shared| update::request(shared, UpdateCommand::Check)).await
}

#[tauri::command]
pub(crate) async fn update_install(app: AppHandle) -> Result<UpdateStatus, String> {
    blocking(app, |_, shared| update::request(shared, UpdateCommand::Install)).await
}

#[tauri::command]
pub(crate) fn update_restart(app: AppHandle) {
    update::restart(&app);
}

#[tauri::command]
pub(crate) fn update_open_release(app: AppHandle) {
    update::open_release_page(&app);
}

#[tauri::command]
pub(crate) fn update_skip(app: AppHandle) {
    update::skip(&app);
}

#[tauri::command]
pub(crate) async fn release_notes_get(app: AppHandle) -> Result<ReleaseNotesResult, String> {
    blocking(app, |_, shared| match BlockingHttpClient::new(GitHubPolicy) {
        Ok(http) => lock(&shared.release_notes).get(&http, Timestamp::now()),
        Err(e) => ReleaseNotesResult {
            feed: String::new(),
            error: Some(e.to_string()),
        },
    })
    .await
}

#[tauri::command]
pub(crate) fn app_quit(app: AppHandle) {
    app.exit(0);
}
