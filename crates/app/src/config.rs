use std::fs;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime};

use tauri::{AppHandle, Manager};

use crate::settings;
use crate::state::{Shared, lock, report};

/// 変更を保存する間隔と、手で編集されたかを見る間隔
const INTERVAL: Duration = Duration::from_secs(1);

fn modified(shared: &Shared) -> Option<SystemTime> {
    let path = lock(&shared.store).path().to_path_buf();
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// 保存待ちの変更を書く。なければ、手で編集されたconfig.jsonを読み直して反映する
fn sync(app: &AppHandle, shared: &Shared, edited: bool) {
    let reloaded = {
        let mut store = lock(&shared.store);
        if store.is_dirty() {
            if let Err(e) = store.save() {
                report("設定を保存できませんでした", e);
            }
            None
        } else if edited {
            store.reload().map(|prev| (prev, store.value().clone()))
        } else {
            None
        }
    };
    if let Some((prev, next)) = reloaded {
        settings::apply(app, &prev, &next);
    }
}

pub(crate) fn spawn(app: AppHandle) {
    thread::spawn(move || {
        let shared = Arc::clone(&app.state::<Arc<Shared>>());
        let mut seen = modified(&shared);
        loop {
            thread::sleep(INTERVAL);
            let current = modified(&shared);
            sync(&app, &shared, current != seen);
            seen = current;
        }
    });
}
