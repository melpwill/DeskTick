use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::page::query_script;
use crate::screen;
use crate::state::report;
use crate::{PRODUCT_NAME, WEBVIEW_ARGS};

const LABEL: &str = "settings";

fn show_centered(window: WebviewWindow) -> tauri::Result<WebviewWindow> {
    screen::center_in_work_area(&window)?;
    window.show()?;
    Ok(window)
}

fn create(app: &AppHandle, tab: &str) -> tauri::Result<WebviewWindow> {
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("static/settings.html".into()))
        .title(format!("{PRODUCT_NAME} 設定"))
        .inner_size(860.0, 680.0)
        .min_inner_size(720.0, 480.0)
        .initialization_script(query_script([("tab", tab)]))
        .additional_browser_args(WEBVIEW_ARGS)
        .visible(false)
        .build()
        .and_then(show_centered)
}

fn bring_to_front(app: &AppHandle, window: &WebviewWindow, tab: &str) -> tauri::Result<()> {
    app.emit_to(LABEL, "settings:tab", tab)?;
    window.unminimize()?;
    window.show()?;
    window.set_focus()
}

/// 設定画面を開く。開いていれば、指定のタブに切り替えて前に出す
pub(crate) fn open(app: &AppHandle, tab: &str) {
    let result = match app.get_webview_window(LABEL) {
        Some(window) => bring_to_front(app, &window, tab),
        None => create(app, tab).map(drop),
    };
    if let Err(e) = result {
        report("設定画面を開けませんでした", e);
    }
}

const LICENSES_LABEL: &str = "licenses";

fn create_licenses(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    WebviewWindowBuilder::new(app, LICENSES_LABEL, WebviewUrl::App("static/licenses.html".into()))
        .title(format!("{PRODUCT_NAME} ライセンスの一覧"))
        .inner_size(760.0, 640.0)
        .additional_browser_args(WEBVIEW_ARGS)
        .visible(false)
        .build()
        .and_then(show_centered)
}

pub(crate) fn open_licenses(app: &AppHandle) {
    let result = match app.get_webview_window(LICENSES_LABEL) {
        Some(window) => window
            .unminimize()
            .and_then(|()| window.show())
            .and_then(|()| window.set_focus()),
        None => create_licenses(app).map(drop),
    };
    if let Err(e) = result {
        report("ライセンスの一覧を開けませんでした", e);
    }
}
