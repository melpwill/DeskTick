use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::page::query_script;
use crate::state::report;
use crate::{PRODUCT_NAME, WEBVIEW_ARGS};

const LABEL: &str = "settings";

fn create(app: &AppHandle, tab: &str) -> tauri::Result<WebviewWindow> {
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("static/settings.html".into()))
        .title(format!("{PRODUCT_NAME} 設定"))
        .inner_size(860.0, 680.0)
        .min_inner_size(720.0, 480.0)
        .initialization_script(query_script([("tab", tab)]))
        .additional_browser_args(WEBVIEW_ARGS)
        .build()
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
