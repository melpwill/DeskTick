use std::fmt::Display;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};

use crate::PRODUCT_NAME;
use crate::state::report;

static SAVE_FAILED: AtomicBool = AtomicBool::new(false);

/// メッセージボックスを出し、押されたボタンの位置を返す
pub(crate) fn ask(level: MessageLevel, text: String, labels: &[&str]) -> Option<usize> {
    let label = |i: usize| labels.get(i).map(|l| (*l).to_owned()).unwrap_or_default();
    let buttons = match labels.len() {
        0 => MessageButtons::Ok,
        1 => MessageButtons::OkCustom(label(0)),
        2 => MessageButtons::OkCancelCustom(label(0), label(1)),
        _ => MessageButtons::YesNoCancelCustom(label(0), label(1), label(2)),
    };
    let result = MessageDialog::new()
        .set_level(level)
        .set_title(PRODUCT_NAME)
        .set_description(text)
        .set_buttons(buttons)
        .show();
    match result {
        MessageDialogResult::Custom(l) => labels.iter().position(|x| *x == l),
        MessageDialogResult::Ok | MessageDialogResult::Yes => Some(0),
        MessageDialogResult::No => Some(1),
        MessageDialogResult::Cancel => None,
    }
}

/// 見出しと詳しい説明を、空行で区切ってつなぐ
pub(crate) fn text(message: &str, detail: &str) -> String {
    [message, detail]
        .into_iter()
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn show_async(level: MessageLevel, text: String) {
    thread::spawn(move || ask(level, text, &["OK"]));
}

/// 知らせる
pub(crate) fn info_async(message: &str, detail: &str) {
    show_async(MessageLevel::Info, text(message, detail));
}

/// 失敗を記録し、メッセージボックスでも知らせる
pub(crate) fn error(context: &str, e: impl Display) {
    report(context, &e);
    ask(MessageLevel::Error, text(context, &e.to_string()), &["OK"]);
}

/// 失敗を記録し、メッセージボックスでも知らせる。閉じられるのを待たない
pub(crate) fn error_async(context: &str, e: impl Display) {
    report(context, &e);
    show_async(MessageLevel::Error, text(context, &e.to_string()));
}

/// 設定の保存の失敗を記録する
pub(crate) fn save_failed(e: impl Display) {
    report("設定を保存できませんでした", &e);
    if !SAVE_FAILED.swap(true, Ordering::SeqCst) {
        show_async(
            MessageLevel::Warning,
            text("設定を保存できませんでした", &e.to_string()),
        );
    }
}
