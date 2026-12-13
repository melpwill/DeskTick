use std::sync::Arc;
use std::sync::atomic::Ordering;

use desktick_core::config::ClockSettings;
use desktick_core::placement::{Point, Rect, Size, anchored_bounds, content_size, default_position};
use tauri::{AppHandle, LogicalPosition, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::screen::{bounds, set_bounds, work_area};
use crate::state::{Shared, lock, report};
use crate::{PRODUCT_NAME, WEBVIEW_ARGS};

pub(crate) const LABEL: &str = "clock";

/// 大きさは、画面が内容の大きさを知らせてきたときに決める
const INITIAL_SIZE: (f64, f64) = (200.0, 80.0);

pub(crate) fn create(app: &AppHandle, settings: &ClockSettings) -> tauri::Result<WebviewWindow> {
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("static/index.html".into()))
        .title(PRODUCT_NAME)
        .inner_size(INITIAL_SIZE.0, INITIAL_SIZE.1)
        .visible(false)
        .focused(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .skip_taskbar(true)
        .always_on_top(settings.always_on_top)
        .additional_browser_args(WEBVIEW_ARGS)
        .build()
}

pub(crate) fn window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(LABEL)
}

fn default_bounds(app: &AppHandle, settings: &ClockSettings, size: Size) -> Option<Rect> {
    work_area(app, settings).map(|area| Rect::new(default_position(area, &settings.position, size), size))
}

/// 時計を設定の角に戻す
pub(crate) fn move_to_default(window: &WebviewWindow, settings: &ClockSettings) -> tauri::Result<()> {
    let size = bounds(window)?.size();
    match default_bounds(window.app_handle(), settings, size) {
        Some(Rect { x, y, .. }) => window.set_position(LogicalPosition::new(x, y)),
        None => Ok(()),
    }
}

pub(crate) fn reset_position(app: &AppHandle) {
    let settings = lock(&app.state::<Arc<Shared>>().store).value().clone();
    if let Some(Err(e)) = window(app).map(|w| move_to_default(&w, &settings)) {
        report("時計を動かせませんでした", e);
    }
}

/// 画面が知らせた内容の大きさに合わせる。最初の1回は設定の角に置いて表示する
pub(crate) fn fit_content(window: &WebviewWindow, shared: &Arc<Shared>, width: f64, height: f64) -> tauri::Result<()> {
    let size = content_size(width, height);
    let settings = lock(&shared.store).value().clone();
    if shared.placed.swap(true, Ordering::SeqCst) {
        return match anchored_bounds(bounds(window)?, size, settings.position.corner) {
            Some(r) => set_bounds(window, r),
            None => Ok(()),
        };
    }
    let first =
        default_bounds(window.app_handle(), &settings, size).unwrap_or_else(|| Rect::new(Point { x: 0, y: 0 }, size));
    set_bounds(window, first)?;
    window.show()
}

pub(crate) fn toggle(app: &AppHandle) {
    let Some(w) = window(app) else { return };
    let result = if w.is_visible().unwrap_or(false) {
        w.hide()
    } else {
        w.show()
    };
    if let Err(e) = result {
        report("時計の表示を切り替えられませんでした", e);
    }
}

pub(crate) fn show(app: &AppHandle) {
    if let Some(Err(e)) = window(app).map(|w| w.show()) {
        report("時計を表示できませんでした", e);
    }
}
