use std::sync::Arc;

use desktick_core::config::{ClockSettings, SettingsChanges};
use jiff::Timestamp;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};

use crate::state::{Shared, lock, report};
use crate::{clock, tray};

/// 設定の一部を変えて保存し、ウィンドウ・NTP・画面に反映する
pub(crate) fn update(app: &AppHandle, patch: &Value) {
    let shared = app.state::<Arc<Shared>>();
    let (prev, next) = {
        let mut store = lock(&shared.store);
        let prev = store.value().clone();
        store.update(patch);
        if let Err(e) = store.save() {
            report("設定を保存できませんでした", e);
        }
        (prev, store.value().clone())
    };
    apply(app, &prev, &next);
}

pub(crate) fn apply(app: &AppHandle, prev: &ClockSettings, next: &ClockSettings) {
    let shared = app.state::<Arc<Shared>>();
    let changes = SettingsChanges::between(prev, next);
    if let Some(w) = clock::window(app) {
        if changes.always_on_top
            && let Err(e) = w.set_always_on_top(next.always_on_top)
        {
            report("最前面の設定を変えられませんでした", e);
        }
        if changes.position
            && let Err(e) = clock::move_to_default(&w, next)
        {
            report("時計を動かせませんでした", e);
        }
    }
    if lock(&shared.ntp).configure(&next.ntp, Timestamp::now()) {
        let _ = shared.ntp_tx.send(());
    }
    if let Err(e) = app.emit("settings:changed", next) {
        report("設定の変更を画面に伝えられませんでした", e);
    }
    tray::refresh(app);
}
