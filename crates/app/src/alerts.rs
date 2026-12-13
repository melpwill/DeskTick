use std::sync::Arc;
use std::thread;

use desktick_core::alerts::{AlertScheduler, CHECK_INTERVAL, alert_text};
use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use tauri::{AppHandle, Manager};

use crate::state::{Shared, lock};
use crate::{PRODUCT_NAME, toast, tray};

fn clock_time(shared: &Shared, now: Timestamp) -> DateTime {
    TimeZone::system().to_datetime(now + lock(&shared.ntp).offset())
}

pub(crate) fn spawn(app: AppHandle) {
    thread::spawn(move || {
        let shared = Arc::clone(&app.state::<Arc<Shared>>());
        let mut scheduler = AlertScheduler::new(clock_time(&shared, Timestamp::now()));
        loop {
            thread::sleep(CHECK_INTERVAL);
            let now = Timestamp::now();
            let (paused, resumed) = {
                let mut pause = lock(&shared.pause);
                let settled = pause.settle(now);
                let resumed = settled != *pause;
                *pause = settled;
                (settled.is_paused(now), resumed)
            };
            if resumed {
                tray::refresh(&app);
            }
            let alerts = lock(&shared.store).value().alerts.clone();
            let due = scheduler.due(alerts.iter(), clock_time(&shared, now));
            // ダイアログで知らせるアラートも、ダイアログのウィンドウを作るまではトーストで知らせる
            for alert in due.into_iter().filter(|_| !paused) {
                let text = alert_text(alert, PRODUCT_NAME, &mut rand::rng());
                toast::show(&text.title, &text.body);
            }
        }
    });
}
