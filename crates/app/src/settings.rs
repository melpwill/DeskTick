use std::sync::Arc;

use desktick_core::config::{ClockSettings, ConfigStore, SettingsChanges};
use jiff::Timestamp;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};

use crate::state::{Shared, lock, report};
use crate::{clock, ntp, tray};

fn change(app: &AppHandle, edit: impl FnOnce(&mut ConfigStore)) -> ClockSettings {
    let shared = app.state::<Arc<Shared>>();
    let (prev, next) = {
        let mut store = lock(&shared.store);
        let prev = store.value().clone();
        edit(&mut store);
        (prev, store.value().clone())
    };
    apply(app, &prev, &next);
    next
}

pub(crate) fn update(app: &AppHandle, patch: &Value) {
    change(app, |store| store.update(patch));
}

pub(crate) fn reset(app: &AppHandle) -> ClockSettings {
    change(app, ConfigStore::reset)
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
        ntp::wake(&shared);
    }
    if let Err(e) = app.emit("settings:changed", next) {
        report("設定の変更を画面に伝えられませんでした", e);
    }
    tray::refresh(app);
}
