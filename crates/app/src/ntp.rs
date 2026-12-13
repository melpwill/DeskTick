use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use desktick_core::ntp::{NtpClient, NtpStatus, RESUME_POLL, SyncTicket, UdpNtpClient, slept};
use jiff::Timestamp;
use tauri::{AppHandle, Emitter, Manager};

use crate::state::{Shared, lock, report};

/// 予定がないときに、念のため起きる間隔
const IDLE_WAIT: Duration = Duration::from_secs(60 * 60);

fn emit_status(app: &AppHandle, shared: &Shared) {
    let status = lock(&shared.ntp).status().clone();
    if let Err(e) = app.emit("ntp:status", status) {
        report("時刻合わせの状態を画面に伝えられませんでした", e);
    }
}

fn run(app: &AppHandle, shared: &Shared, ticket: &SyncTicket) {
    emit_status(app, shared);
    let result = UdpNtpClient::default().query(ticket.server());
    lock(&shared.ntp).finish(ticket, result, Timestamp::now());
    emit_status(app, shared);
}

/// NTPのスレッドに、すぐ同期するよう知らせる
pub(crate) fn wake(shared: &Shared) {
    let _ = shared.ntp_tx.send(());
}

/// 呼んだスレッドで同期し、終わった後の状態を返す
pub(crate) fn sync_now(app: &AppHandle, shared: &Shared) -> NtpStatus {
    let ticket = lock(&shared.ntp).begin();
    if let Some(ticket) = ticket {
        run(app, shared, &ticket);
    }
    lock(&shared.ntp).status().clone()
}

/// スリープからの復帰を見つけたら、すぐ同期するよう知らせる
pub(crate) fn watch_resume(app: AppHandle) {
    thread::spawn(move || {
        let shared = Arc::clone(&app.state::<Arc<Shared>>());
        let mut before = Timestamp::now();
        loop {
            thread::sleep(RESUME_POLL);
            let now = Timestamp::now();
            if slept(RESUME_POLL, before, now) {
                wake(&shared);
            }
            before = now;
        }
    });
}

/// NTPのスレッドを動かす。`wake`に送られるか、予定の時刻になったら同期する
pub(crate) fn spawn(app: AppHandle, wake: Receiver<()>) {
    thread::spawn(move || {
        let shared = Arc::clone(&app.state::<Arc<Shared>>());
        loop {
            let next = lock(&shared.ntp).next_sync_at();
            let wait = next.map_or(IDLE_WAIT, |t| {
                Duration::try_from(t.duration_since(Timestamp::now())).unwrap_or(Duration::ZERO)
            });
            let forced = match wake.recv_timeout(wait) {
                Ok(()) => true,
                Err(RecvTimeoutError::Timeout) => false,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            let ticket = {
                let mut ntp = lock(&shared.ntp);
                let due = ntp.next_sync_at().is_some_and(|t| Timestamp::now() >= t);
                (forced || due).then(|| ntp.begin()).flatten()
            };
            if let Some(ticket) = ticket {
                run(&app, &shared, &ticket);
            }
        }
    });
}
