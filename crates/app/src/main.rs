#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod alerts;
mod autostart;
mod clock;
mod commands;
mod config;
mod dialogs;
mod fonts;
mod message;
mod ntp;
mod page;
mod paths;
mod screen;
mod settings;
mod settings_window;
mod state;
mod toast;
mod tray;
mod update;
mod webview2;

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};

use desktick_core::cli::settings_tab;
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
            message::save_failed(e);
        }
        (store.value().clone(), store.is_read_only())
    };
    clock::create(app, &settings)?;
    tray::create(app)?;
    if lock(&shared.ntp).configure(&settings.ntp, Timestamp::now()) {
        ntp::wake(&shared);
    }
    ntp::spawn(app.clone(), ntp_wake);
    ntp::watch_resume(app.clone());
    alerts::spawn(app.clone());
    update::spawn(app.clone(), update_commands);
    config::spawn(app.clone());
    if read_only {
        toast::show(
            &format!("{PRODUCT_NAME}の設定を保存できません"),
            "config.jsonが新しいバージョンのDeskTickで作られているため、上書きしないようにしています。",
        );
    }
    open_settings_from_args(app, std::env::args());
    Ok(())
}

fn open_settings_from_args(app: &AppHandle, args: impl IntoIterator<Item = String>) {
    if let Some(tab) = settings_tab(args) {
        settings_window::open(app, &tab);
    }
}

fn main() {
    let paths = Paths::resolve();
    if paths.exe.as_deref().is_some_and(update::apply_staged) || !webview2::ensure_installed() {
        return;
    }
    let (ntp_tx, ntp_rx) = mpsc::channel();
    let (update_tx, update_rx) = mpsc::channel();
    let shared = Arc::new(Shared::new(paths, ntp_tx, update_tx));
    let built = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            clock::show(app);
            open_settings_from_args(app, args);
        }))
        .plugin(tauri_plugin_opener::init())
        .manage(shared)
        .invoke_handler(tauri::generate_handler![
            commands::settings_get,
            commands::settings_update,
            commands::settings_reset,
            commands::clock_size,
            commands::clock_reset_position,
            commands::clock_menu,
            commands::alert_dialog_size,
            commands::window_close,
            commands::alert_test,
            commands::ntp_status,
            commands::ntp_sync,
            commands::fonts_list,
            commands::displays_list,
            commands::autostart_get,
            commands::autostart_set,
            commands::app_info,
            commands::open_settings_folder,
            commands::open_licenses,
            commands::update_status,
            commands::update_check,
            commands::update_install,
            commands::update_restart,
            commands::update_open_release,
            commands::update_skip,
            commands::release_notes_get,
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
        Err(e) => message::error("起動できませんでした", e),
    }
}
