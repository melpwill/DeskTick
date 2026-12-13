use std::sync::Arc;
use std::sync::atomic::Ordering;

use desktick_core::config::ClockSettings;
use desktick_core::placement::{Point, Rect, Size, anchored_bounds, content_size, default_position, pick_display};
use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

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

fn work_area(window: &WebviewWindow, settings: &ClockSettings) -> Option<Rect> {
    let monitors = window.available_monitors().ok()?;
    let primary = window.primary_monitor().ok()??;
    let monitor = pick_display(&monitors, settings.position.display, &primary);
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    let origin = area.position.to_logical::<i32>(scale);
    let size = area.size.to_logical::<i32>(scale);
    Some(Rect {
        x: origin.x,
        y: origin.y,
        width: size.width,
        height: size.height,
    })
}

fn bounds(window: &WebviewWindow) -> tauri::Result<Rect> {
    let scale = window.scale_factor()?;
    let origin = window.outer_position()?.to_logical::<i32>(scale);
    let size = window.outer_size()?.to_logical::<i32>(scale);
    Ok(Rect {
        x: origin.x,
        y: origin.y,
        width: size.width,
        height: size.height,
    })
}

fn set_bounds(window: &WebviewWindow, r: Rect) -> tauri::Result<()> {
    window.set_size(LogicalSize::new(r.width, r.height))?;
    window.set_position(LogicalPosition::new(r.x, r.y))
}

fn default_bounds(window: &WebviewWindow, settings: &ClockSettings, size: Size) -> Option<Rect> {
    work_area(window, settings).map(|area| Rect::new(default_position(area, &settings.position, size), size))
}

/// 時計を設定の角に戻す
pub(crate) fn move_to_default(window: &WebviewWindow, settings: &ClockSettings) -> tauri::Result<()> {
    let size = bounds(window)?.size();
    match default_bounds(window, settings, size) {
        Some(Rect { x, y, .. }) => window.set_position(LogicalPosition::new(x, y)),
        None => Ok(()),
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
    let first = default_bounds(window, &settings, size).unwrap_or_else(|| Rect::new(Point { x: 0, y: 0 }, size));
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
