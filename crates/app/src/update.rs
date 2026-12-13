use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread;
use std::time::Instant;

use desktick_core::net::BlockingHttpClient;
use desktick_core::update::{
    FIRST_CHECK_DELAY, FsUpdateFiles, GitHubPolicy, TICK_INTERVAL, UPDATE_PUBLIC_KEYS, UpdateEvents, UpdateState,
    UpdateStatus, Updater, UpdaterConfig, swap_in, take_staged, trusted_keys,
};
use desktick_core::version::Version;
use jiff::Timestamp;
use tauri::{AppHandle, Emitter, Manager};

use crate::state::{Shared, lock, report};
use crate::{PRODUCT_NAME, toast, tray};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UpdateCommand {
    Check,
    Install,
}

fn current_version() -> Option<Version> {
    env!("CARGO_PKG_VERSION").parse().ok()
}

fn relaunch(exe: &Path) -> bool {
    Command::new(exe)
        .spawn()
        .map_err(|e| report("新しいバージョンを起動できませんでした", e))
        .is_ok()
}

pub(crate) fn apply_staged(exe: &Path) -> bool {
    current_version().is_some_and(|v| take_staged(exe, &v))
        && swap_in(exe)
            .map_err(|e| report("更新を適用できませんでした", e))
            .is_ok()
        && relaunch(exe)
}

/// 更新の状態を、共有の状態・画面・トレイに伝える
#[derive(Debug)]
struct Events {
    app: AppHandle,
}

impl UpdateEvents for Events {
    fn status_changed(&self, status: &UpdateStatus) {
        *lock(&self.app.state::<Arc<Shared>>().update) = Some(status.clone());
        if let Err(e) = self.app.emit("update:status", status) {
            report("更新の状態を画面に伝えられませんでした", e);
        }
        tray::refresh(&self.app);
    }

    fn notify(&self, title: &str, body: &str) {
        toast::show(title, body);
    }
}

/// メニューから確認・更新したときに、結果をトーストで知らせる
fn announce(status: &UpdateStatus) {
    let latest = status.latest_version.as_deref().unwrap_or_default();
    match status.state {
        UpdateState::Latest => toast::show(&format!("最新のバージョン (v{}) です", status.current_version), ""),
        UpdateState::Available => toast::show(
            &format!("{PRODUCT_NAME} v{latest} があります"),
            status
                .install_blocked
                .as_deref()
                .unwrap_or("トレイのメニューから更新できます。"),
        ),
        UpdateState::Ready => toast::show(
            &format!("{PRODUCT_NAME} v{latest} に更新しました"),
            "トレイのメニューから再起動すると、新しいバージョンになります。",
        ),
        UpdateState::Error => toast::show(
            "更新を確認できませんでした",
            status.error.as_deref().unwrap_or_default(),
        ),
        UpdateState::Idle | UpdateState::Checking | UpdateState::Downloading => {}
    }
}

pub(crate) fn spawn(app: AppHandle, commands: Receiver<UpdateCommand>) {
    thread::spawn(move || {
        let shared = Arc::clone(&app.state::<Arc<Shared>>());
        let (Some(current_version), Ok(http)) = (current_version(), BlockingHttpClient::new(GitHubPolicy)) else {
            report("更新の確認を始められませんでした", "初期化に失敗しました");
            return;
        };
        let config = UpdaterConfig {
            product: PRODUCT_NAME.to_owned(),
            current_version,
            exe: shared.paths.exe.clone(),
            keys: trusted_keys(UPDATE_PUBLIC_KEYS),
        };
        let mut updater = Updater::new(config, http, FsUpdateFiles, Events { app: app.clone() });
        Events { app }.status_changed(&updater.status());
        let mut first = true;
        let mut next_tick = Instant::now() + FIRST_CHECK_DELAY;
        loop {
            match commands.recv_timeout(next_tick.saturating_duration_since(Instant::now())) {
                Ok(UpdateCommand::Check) => announce(&updater.check(Timestamp::now())),
                Ok(UpdateCommand::Install) => announce(&updater.install()),
                Err(RecvTimeoutError::Timeout) => {
                    let settings = lock(&shared.store).value().update.clone();
                    updater.tick(first, &settings, Timestamp::now());
                    first = false;
                    next_tick = Instant::now() + TICK_INTERVAL;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
}

/// メニューの更新の項目を押したとき
pub(crate) fn on_menu(app: &AppHandle) {
    let shared = app.state::<Arc<Shared>>();
    let state = lock(&shared.update).as_ref().map(|s| s.state);
    let command = match state {
        Some(UpdateState::Ready) => return restart(app),
        Some(UpdateState::Available) => UpdateCommand::Install,
        _ => UpdateCommand::Check,
    };
    let _ = shared.update_tx.send(command);
}

/// 終了してexeを差し替え、新しいバージョンで起動し直す
pub(crate) fn restart(app: &AppHandle) {
    app.state::<Arc<Shared>>().relaunch.store(true, Ordering::SeqCst);
    app.exit(0);
}

/// 終了するとき、設定を保存し、ダウンロード済みの更新があればexeを差し替える
pub(crate) fn on_exit(app: &AppHandle) {
    let shared = app.state::<Arc<Shared>>();
    if let Err(e) = lock(&shared.store).save() {
        report("設定を保存できませんでした", e);
    }
    let ready = lock(&shared.update)
        .as_ref()
        .is_some_and(|s| s.state == UpdateState::Ready);
    let Some(exe) = shared.paths.exe.as_deref().filter(|_| ready) else {
        return;
    };
    if let Err(e) = swap_in(exe) {
        report("更新を適用できませんでした", e);
        return;
    }
    if shared.relaunch.load(Ordering::SeqCst) {
        // 新しいバージョンが2重起動と判定しないよう、先にロックを手放す
        tauri_plugin_single_instance::destroy(app);
        relaunch(exe);
    }
}
