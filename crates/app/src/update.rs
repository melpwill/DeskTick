use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Instant;

use desktick_core::net::{BlockingHttpClient, UrlPolicy};
use desktick_core::update::{
    FIRST_CHECK_DELAY, FsUpdateFiles, GitHubPolicy, RELEASES_PAGE, TICK_INTERVAL, UPDATE_PUBLIC_KEYS, UpdateEvents,
    UpdateState, UpdateStatus, Updater, UpdaterConfig, swap_in, take_staged, trusted_keys,
};
use desktick_core::version::Version;
use jiff::Timestamp;
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_opener::OpenerExt;
use url::Url;

use crate::state::{Shared, lock, report};
use crate::{PRODUCT_NAME, settings, toast, tray};

/// 確認・更新の結果の返し先
#[derive(Debug)]
pub(crate) enum Reply {
    Toast,
    Caller(Sender<UpdateStatus>),
}

#[derive(Debug)]
pub(crate) enum UpdateCommand {
    Check(Reply),
    Install(Reply),
}

fn current_version() -> Option<Version> {
    env!("CARGO_PKG_VERSION").parse().ok()
}

/// 更新のスレッドが最初の状態を知らせるまでの状態
pub(crate) fn initial_status() -> UpdateStatus {
    UpdateStatus {
        state: UpdateState::Idle,
        current_version: env!("CARGO_PKG_VERSION").to_owned(),
        latest_version: None,
        release_url: RELEASES_PAGE.to_owned(),
        progress: None,
        error: None,
        last_checked: None,
        install_blocked: None,
    }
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
        *lock(&self.app.state::<Arc<Shared>>().update) = status.clone();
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

impl Reply {
    fn send(self, status: &UpdateStatus) {
        match self {
            Self::Toast => announce(status),
            Self::Caller(tx) => {
                let _ = tx.send(status.clone());
            }
        }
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
                Ok(UpdateCommand::Check(reply)) => reply.send(&updater.check(Timestamp::now())),
                Ok(UpdateCommand::Install(reply)) => reply.send(&updater.install()),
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

/// 更新のスレッドに頼み、結果を待つ
pub(crate) fn request(shared: &Shared, command: fn(Reply) -> UpdateCommand) -> UpdateStatus {
    let (tx, rx) = mpsc::channel();
    shared
        .update_tx
        .send(command(Reply::Caller(tx)))
        .ok()
        .and_then(|()| rx.recv().ok())
        .unwrap_or_else(|| lock(&shared.update).clone())
}

/// メニューの更新の項目を押したとき
pub(crate) fn on_menu(app: &AppHandle) {
    let shared = app.state::<Arc<Shared>>();
    let state = lock(&shared.update).state;
    let command = match state {
        UpdateState::Ready => return restart(app),
        UpdateState::Available => UpdateCommand::Install(Reply::Toast),
        _ => UpdateCommand::Check(Reply::Toast),
    };
    let _ = shared.update_tx.send(command);
}

pub(crate) fn skip(app: &AppHandle) {
    let latest = lock(&app.state::<Arc<Shared>>().update).latest_version.clone();
    if let Some(v) = latest {
        settings::update(app, &json!({ "update": { "skipVersion": v } }));
    }
}

pub(crate) fn open_release_page(app: &AppHandle) {
    let url = lock(&app.state::<Arc<Shared>>().update).release_url.clone();
    if !Url::parse(&url).is_ok_and(|u| GitHubPolicy.allows(&u)) {
        return;
    }
    if let Err(e) = app.opener().open_url(url, None::<&str>) {
        report("リリースページを開けませんでした", e);
    }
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
    let ready = lock(&shared.update).state == UpdateState::Ready;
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
