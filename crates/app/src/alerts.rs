use std::sync::Arc;
use std::thread;

use desktick_core::alerts::{AlertDef, AlertMode, AlertScheduler, CHECK_INTERVAL, alert_text, safe_color};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use tauri::{AppHandle, Manager};

use crate::state::{Shared, lock};
use crate::{PRODUCT_NAME, dialogs, ntp, toast, tray};

/// 1秒ごとの確認がこれより長く空いたら、スリープから戻ったとみなす
const RESUME_GAP: SignedDuration = SignedDuration::from_secs(30);

fn clock_time(shared: &Shared, now: Timestamp) -> DateTime {
    TimeZone::system().to_datetime(now + lock(&shared.ntp).offset())
}

pub(crate) fn notify(app: &AppHandle, alert: &AlertDef) {
    let text = alert_text(alert, PRODUCT_NAME, &mut rand::rng());
    match alert.mode {
        AlertMode::Dialog => dialogs::show(app, &text, safe_color(&alert.color)),
        AlertMode::Toast => toast::show(&text.title, &text.body),
    }
}

/// 一時停止の期限を過ぎていれば再開し、今止めているかを返す
fn settle_pause(app: &AppHandle, shared: &Shared, now: Timestamp) -> bool {
    let (paused, resumed) = {
        let mut pause = lock(&shared.pause);
        let settled = pause.settle(now);
        let resumed = settled != *pause;
        *pause = settled;
        (settled.is_paused(now), resumed)
    };
    if resumed {
        tray::refresh(app);
    }
    paused
}

pub(crate) fn spawn(app: AppHandle) {
    thread::spawn(move || {
        let shared = Arc::clone(&app.state::<Arc<Shared>>());
        let mut scheduler = AlertScheduler::new(clock_time(&shared, Timestamp::now()));
        let mut last = Timestamp::now();
        loop {
            thread::sleep(CHECK_INTERVAL);
            let now = Timestamp::now();
            if now.duration_since(last) > RESUME_GAP {
                ntp::wake(&shared);
            }
            last = now;
            let paused = settle_pause(&app, &shared, now);
            let alerts = lock(&shared.store).value().alerts.clone();
            let due = scheduler.due(alerts.iter(), clock_time(&shared, now));
            for alert in due.into_iter().filter(|_| !paused) {
                notify(&app, alert);
            }
        }
    });
}
