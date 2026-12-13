use std::sync::Arc;

use desktick_core::alerts::AlertText;
use desktick_core::placement::{Size, content_size, stack_bounds};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

use crate::page::query_script;
use crate::screen::{set_bounds, work_area};
use crate::state::{Shared, lock, report};
use crate::{PRODUCT_NAME, WEBVIEW_ARGS, message};

const LABEL_PREFIX: &str = "alert-";
const GAP: i32 = 12;
const INITIAL_SIZE: (f64, f64) = (360.0, 120.0);

/// 開いているダイアログ通知。画面が内容の大きさを知らせるまでは`size`がない
#[derive(Debug, Default)]
pub(crate) struct Dialogs {
    created: u64,
    open: Vec<(String, Option<Size>)>,
}

impl Dialogs {
    fn add(&mut self) -> String {
        self.created += 1;
        let label = format!("{LABEL_PREFIX}{}", self.created);
        self.open.push((label.clone(), None));
        label
    }

    fn remove(&mut self, label: &str) {
        self.open.retain(|(l, _)| l != label);
    }

    /// 大きさを記録する。最初に知らされたときはtrue
    fn resize(&mut self, label: &str, size: Size) -> Option<bool> {
        let (_, slot) = self.open.iter_mut().find(|(l, _)| l == label)?;
        Some(slot.replace(size).is_none())
    }

    fn sized(&self) -> (Vec<String>, Vec<Size>) {
        self.open.iter().filter_map(|(l, s)| s.map(|s| (l.clone(), s))).unzip()
    }
}

/// 画面の右下から上へ積み重ねる
fn layout(app: &AppHandle) {
    let shared = app.state::<Arc<Shared>>();
    let settings = lock(&shared.store).value().clone();
    let Some(area) = work_area(app, &settings) else { return };
    // ウィンドウの操作はメインスレッドを待つので、ロックを手放してから動かす
    let (labels, sizes) = lock(&shared.dialogs).sized();
    for (label, rect) in labels.iter().zip(stack_bounds(area, &sizes, GAP)) {
        if let Some(Err(e)) = app.get_webview_window(label).map(|w| set_bounds(&w, rect)) {
            report("ダイアログ通知を動かせませんでした", e);
        }
    }
}

fn closed(app: &AppHandle, label: &str) {
    lock(&app.state::<Arc<Shared>>().dialogs).remove(label);
    layout(app);
}

pub(crate) fn show(app: &AppHandle, text: &AlertText, color: &str) {
    let label = lock(&app.state::<Arc<Shared>>().dialogs).add();
    let script = query_script([
        ("app", PRODUCT_NAME),
        ("title", text.title.as_str()),
        ("body", text.body.as_str()),
        ("color", color),
    ]);
    let built = WebviewWindowBuilder::new(app, &label, WebviewUrl::App("static/alert.html".into()))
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
        .always_on_top(true)
        .initialization_script(script)
        .additional_browser_args(WEBVIEW_ARGS)
        .build();
    match built {
        Ok(window) => {
            let app = app.clone();
            window.on_window_event(move |event| {
                if let WindowEvent::Destroyed = event {
                    closed(&app, &label);
                }
            });
        }
        Err(e) => {
            report("ダイアログ通知を出せませんでした", e);
            message::info_async(&text.title, &text.body);
            closed(app, &label);
        }
    }
}

/// 画面が知らせた内容の大きさに合わせて並べ直す。最初の1回で表示する
pub(crate) fn fit_content(window: &WebviewWindow, width: f64, height: f64) {
    let app = window.app_handle();
    let first = lock(&app.state::<Arc<Shared>>().dialogs).resize(window.label(), content_size(width, height));
    layout(app);
    if first == Some(true)
        && let Err(e) = window.show()
    {
        report("ダイアログ通知を表示できませんでした", e);
    }
}
