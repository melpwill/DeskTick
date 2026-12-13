// 配布版ではコンソールを開かない
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod alerts;
mod clock;
mod commands;
mod ntp;
mod paths;
mod settings;
mod state;
mod toast;
mod tray;
mod update;

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};

use jiff::Timestamp;
use tauri::{AppHandle, Manager, RunEvent};

use crate::paths::Paths;
use crate::state::{Shared, lock, report};
use crate::update::UpdateCommand;

pub(crate) const PRODUCT_NAME: &str = "DeskTick";

pub(crate) const WEBVIEW_ARGS: &str = "--disable-gpu --in-process-gpu --renderer-process-limit=1 \
    --disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion";

fn setup(app: &AppHandle, ntp_wake: Receiver<()>, update_commands: Receiver<UpdateCommand>) -> tauri::Result<()> {
    if let Err(e) = toast::register_app_id() {
        report("通知の登録に失敗しました", e);
    }
    let shared = Arc::clone(&app.state::<Arc<Shared>>());
    let (settings, read_only) = {
        let mut store = lock(&shared.store);
        // なければ作り、古い版なら書き直す
        if let Err(e) = store.save() {
            report("設定を保存できませんでした", e);
        }
        (store.value().clone(), store.is_read_only())
    };
    clock::create(app, &settings)?;
    tray::create(app)?;
    if lock(&shared.ntp).configure(&settings.ntp, Timestamp::now()) {
        let _ = shared.ntp_tx.send(());
    }
    ntp::spawn(app.clone(), ntp_wake);
    alerts::spawn(app.clone());
    update::spawn(app.clone(), update_commands);
    if read_only {
        toast::show(
            &format!("{PRODUCT_NAME}の設定を保存できません"),
            "config.jsonが新しいバージョンのDeskTickで作られているため、上書きしないようにしています。",
        );
    }
    Ok(())
}

fn main() {
    let paths = Paths::resolve();
    if paths.exe.as_deref().is_some_and(update::apply_staged) {
        return;
    }
    let (ntp_tx, ntp_rx) = mpsc::channel();
    let (update_tx, update_rx) = mpsc::channel();
    let shared = Arc::new(Shared::new(paths, ntp_tx, update_tx));
    let built = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| clock::show(app)))
        .manage(shared)
        .invoke_handler(tauri::generate_handler![
            commands::settings_get,
            commands::ntp_status,
            commands::clock_size,
            commands::clock_menu,
            commands::app_quit,
        ])
        .on_menu_event(|app, event| tray::on_menu(app, event.id().as_ref()))
        .setup(move |app| Ok(setup(app.handle(), ntp_rx, update_rx)?))
        .build(tauri::generate_context!());
    match built {
        Ok(app) => app.run(|app, event| {
            if let RunEvent::Exit = event {
                update::on_exit(app);
            }
        }),
        Err(e) => report("起動できませんでした", e),
    }
}
