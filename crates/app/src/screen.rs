use desktick_core::config::ClockSettings;
use desktick_core::placement::{Display, DisplayInfo, Rect, Size, display_infos, pick_display};
use tauri::{AppHandle, LogicalPosition, LogicalSize, Monitor, WebviewWindow};

fn logical_rect(position: tauri::PhysicalPosition<i32>, size: tauri::PhysicalSize<u32>, scale: f64) -> Rect {
    let origin = position.to_logical::<i32>(scale);
    let size = size.to_logical::<i32>(scale);
    Rect {
        x: origin.x,
        y: origin.y,
        width: size.width,
        height: size.height,
    }
}

/// 設定で選んだディスプレイの作業領域
pub(crate) fn work_area(app: &AppHandle, settings: &ClockSettings) -> Option<Rect> {
    let monitors = app.available_monitors().ok()?;
    let primary = app.primary_monitor().ok()??;
    let monitor = pick_display(&monitors, settings.position.display, &primary);
    let area = monitor.work_area();
    Some(logical_rect(area.position, area.size, monitor.scale_factor()))
}

pub(crate) fn bounds(window: &WebviewWindow) -> tauri::Result<Rect> {
    Ok(logical_rect(
        window.outer_position()?,
        window.outer_size()?,
        window.scale_factor()?,
    ))
}

pub(crate) fn set_bounds(window: &WebviewWindow, r: Rect) -> tauri::Result<()> {
    window.set_size(LogicalSize::new(r.width, r.height))?;
    window.set_position(LogicalPosition::new(r.x, r.y))
}

fn display(index: usize, monitor: &Monitor) -> Display {
    let size = monitor.size().to_logical::<i32>(monitor.scale_factor());
    Display {
        id: i64::try_from(index).unwrap_or(i64::MAX),
        name: String::new(),
        size: Size {
            width: size.width,
            height: size.height,
        },
    }
}

/// 設定画面で選ぶディスプレイの一覧
pub(crate) fn displays(app: &AppHandle) -> Vec<DisplayInfo> {
    let monitors = app.available_monitors().unwrap_or_default();
    let primary = app.primary_monitor().ok().flatten();
    let primary_id = monitors
        .iter()
        .position(|m| primary.as_ref().is_some_and(|p| p.name() == m.name()))
        .and_then(|i| i64::try_from(i).ok())
        .unwrap_or(-1);
    let displays: Vec<Display> = monitors.iter().enumerate().map(|(i, m)| display(i, m)).collect();
    display_infos(&displays, primary_id)
}
