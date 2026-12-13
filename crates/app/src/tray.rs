use std::sync::Arc;

use desktick_core::alerts::{AlertPause, PAUSE_CHOICES};
use desktick_core::cli::DEFAULT_SETTINGS_TAB;
use desktick_core::update::{UpdateState, UpdateStatus};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::json;
use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

use crate::state::{Shared, lock, report};
use crate::{PRODUCT_NAME, clock, settings, settings_window, update};

const TRAY_ID: &str = "main";
const PAUSE_PREFIX: &str = "pause:";

/// メニューの項目
mod id {
    pub(super) const SETTINGS: &str = "settings";
    pub(super) const TOGGLE: &str = "toggle";
    pub(super) const RESET_POSITION: &str = "reset_position";
    pub(super) const ALWAYS_ON_TOP: &str = "always_on_top";
    pub(super) const RESUME: &str = "resume";
    pub(super) const UPDATE: &str = "update";
    pub(super) const ABOUT: &str = "about";
    pub(super) const QUIT: &str = "quit";
}

/// 更新の項目の文言と、押せるか
fn update_item(s: &UpdateStatus) -> (String, bool) {
    let latest = s.latest_version.as_deref().unwrap_or_default();
    match s.state {
        UpdateState::Checking => ("更新を確認中...".to_owned(), false),
        UpdateState::Downloading => (
            format!("更新をダウンロード中 ({:.0}%)", s.progress.unwrap_or_default() * 100.0),
            false,
        ),
        UpdateState::Ready => (format!("再起動して v{latest} に更新"), true),
        UpdateState::Available if s.install_blocked.is_some() => {
            (format!("v{latest} があります（自動では更新できません）"), false)
        }
        UpdateState::Available => (format!("v{latest} に更新"), true),
        UpdateState::Idle | UpdateState::Latest | UpdateState::Error => ("更新を確認...".to_owned(), true),
    }
}

/// トレイと時計の右クリックで出すメニュー
pub(crate) fn menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let shared = app.state::<Arc<Shared>>();
    let visible = clock::window(app).is_some_and(|w| w.is_visible().unwrap_or(false));
    let on_top = lock(&shared.store).value().always_on_top;
    let pause_text = lock(&shared.pause)
        .settle(Timestamp::now())
        .until_text(&TimeZone::system());
    let (update_label, update_enabled) = update_item(&lock(&shared.update));

    let open_settings = MenuItem::with_id(app, id::SETTINGS, "設定...", true, None::<&str>)?;
    let toggle = MenuItem::with_id(
        app,
        id::TOGGLE,
        if visible { "時計を隠す" } else { "時計を表示" },
        true,
        None::<&str>,
    )?;
    let reset = MenuItem::with_id(app, id::RESET_POSITION, "デフォルト位置に戻す", true, None::<&str>)?;
    let top = CheckMenuItem::with_id(app, id::ALWAYS_ON_TOP, "最前面に固定", true, on_top, None::<&str>)?;
    let pause: Box<dyn IsMenuItem<Wry>> = if let Some(until) = pause_text {
        Box::new(MenuItem::with_id(
            app,
            id::RESUME,
            format!("通知を再開（{until}停止中）"),
            true,
            None::<&str>,
        )?)
    } else {
        let choices = PAUSE_CHOICES
            .iter()
            .enumerate()
            .map(|(i, c)| MenuItem::with_id(app, format!("{PAUSE_PREFIX}{i}"), c.label, true, None::<&str>))
            .collect::<tauri::Result<Vec<_>>>()?;
        let refs: Vec<&dyn IsMenuItem<Wry>> = choices.iter().map(|c| c as &dyn IsMenuItem<Wry>).collect();
        Box::new(Submenu::with_items(app, "通知を一時停止", true, &refs)?)
    };
    let update = MenuItem::with_id(app, id::UPDATE, update_label, update_enabled, None::<&str>)?;
    let about = MenuItem::with_id(app, id::ABOUT, "バージョン情報 / ヘルプ", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, id::QUIT, "終了", true, None::<&str>)?;
    let sep = || PredefinedMenuItem::separator(app);
    Menu::with_items(
        app,
        &[
            &open_settings,
            &toggle,
            &reset,
            &top,
            &sep()?,
            pause.as_ref(),
            &sep()?,
            &update,
            &about,
            &sep()?,
            &quit,
        ],
    )
}

fn tooltip(app: &AppHandle) -> String {
    let shared = app.state::<Arc<Shared>>();
    let until = lock(&shared.pause)
        .settle(Timestamp::now())
        .until_text(&TimeZone::system());
    until.map_or_else(
        || PRODUCT_NAME.to_owned(),
        |u| format!("{PRODUCT_NAME}（通知を停止中：{u}）"),
    )
}

pub(crate) fn create(app: &AppHandle) -> tauri::Result<TrayIcon> {
    let builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip(tooltip(app))
        .menu(&menu(app)?)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                clock::toggle(tray.app_handle());
                refresh(tray.app_handle());
            }
        });
    match app.default_window_icon() {
        Some(icon) => builder.icon(icon.clone()),
        None => builder,
    }
    .build(app)
}

/// 状態が変わったら、メニューとツールチップを作り直す
pub(crate) fn refresh(app: &AppHandle) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else { return };
    let result = menu(app)
        .and_then(|m| tray.set_menu(Some(m)))
        .and_then(|()| tray.set_tooltip(Some(tooltip(app))));
    if let Err(e) = result {
        report("トレイのメニューを更新できませんでした", e);
    }
}

pub(crate) fn on_menu(app: &AppHandle, item: &str) {
    let shared = app.state::<Arc<Shared>>();
    match item {
        id::SETTINGS => settings_window::open(app, DEFAULT_SETTINGS_TAB),
        id::TOGGLE => clock::toggle(app),
        id::RESET_POSITION => clock::reset_position(app),
        id::ALWAYS_ON_TOP => {
            let on_top = lock(&shared.store).value().always_on_top;
            settings::update(app, &json!({ "alwaysOnTop": !on_top }));
        }
        id::RESUME => *lock(&shared.pause) = AlertPause::Active,
        id::UPDATE => update::on_menu(app),
        id::ABOUT => settings_window::open(app, "about"),
        id::QUIT => app.exit(0),
        other => {
            let choice = other
                .strip_prefix(PAUSE_PREFIX)
                .and_then(|i| i.parse::<usize>().ok())
                .and_then(|i| PAUSE_CHOICES.get(i));
            if let Some(c) = choice {
                *lock(&shared.pause) = AlertPause::start(c.minutes, Timestamp::now());
            }
        }
    }
    refresh(app);
}
