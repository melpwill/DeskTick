use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use desktick_core::ntp::{NtpClient, UdpNtpClient};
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

/// NTPのスレッドを動かす。`wake`に送られるか、予定の時刻になったら同期する
pub(crate) fn spawn(app: AppHandle, wake: Receiver<()>) {
    thread::spawn(move || {
        let shared = Arc::clone(&app.state::<Arc<Shared>>());
        let client = UdpNtpClient::default();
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
            let Some(ticket) = ticket else { continue };
            emit_status(&app, &shared);
            let result = client.query(ticket.server());
            lock(&shared.ntp).finish(&ticket, result, Timestamp::now());
            emit_status(&app, &shared);
        }
    });
}
