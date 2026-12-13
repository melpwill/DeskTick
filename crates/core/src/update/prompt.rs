use super::{UpdateState, UpdateStatus};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptLevel {
    Info,
    Warning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptAction {
    Install,
    OpenRelease,
    Restart,
    Close,
}

/// メニューから確認・更新したあとに出すメッセージボックス
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdatePrompt {
    pub level: PromptLevel,
    pub message: String,
    pub detail: String,
    pub buttons: Vec<(PromptAction, &'static str)>,
}

impl UpdatePrompt {
    /// 押されたボタンの位置から、することを決める（範囲外なら閉じる）
    #[must_use]
    pub fn action_at(&self, index: usize) -> PromptAction {
        self.buttons
            .get(index)
            .map_or(PromptAction::Close, |(action, _)| *action)
    }
}

const CLOSE: (PromptAction, &str) = (PromptAction::Close, "閉じる");
const OPEN_RELEASE: (PromptAction, &str) = (PromptAction::OpenRelease, "リリースページを開く");

/// 確認・更新の結果から、出すメッセージボックスを決める。途中の状態なら出さない
#[must_use]
pub fn update_prompt(product: &str, s: &UpdateStatus) -> Option<UpdatePrompt> {
    let latest = s.latest_version.as_deref().unwrap_or_default();
    let info = |message: String, detail: String, buttons| UpdatePrompt {
        level: PromptLevel::Info,
        message,
        detail,
        buttons,
    };
    match s.state {
        UpdateState::Ready => Some(info(
            format!("{product} v{latest} に更新しました"),
            "再起動すると新しいバージョンになります。".to_owned(),
            vec![(PromptAction::Restart, "今すぐ再起動"), (PromptAction::Close, "あとで")],
        )),
        UpdateState::Available => {
            let detail = [
                s.error.as_ref().map(|e| format!("前回の更新に失敗しました: {e}")),
                Some(
                    "更新すると、exeを新しいバージョンに差し替えます。設定（config.json）はそのまま引き継ぎます。"
                        .to_owned(),
                ),
                s.install_blocked.clone(),
            ];
            let buttons = if s.install_blocked.is_some() {
                vec![OPEN_RELEASE, CLOSE]
            } else {
                vec![(PromptAction::Install, "更新する"), OPEN_RELEASE, CLOSE]
            };
            Some(info(
                format!("{product} v{latest} があります（現在 v{}）", s.current_version),
                detail.into_iter().flatten().collect::<Vec<_>>().join("\n"),
                buttons,
            ))
        }
        UpdateState::Latest => Some(info(
            format!("最新のバージョン (v{}) です", s.current_version),
            String::new(),
            vec![CLOSE],
        )),
        UpdateState::Error => Some(UpdatePrompt {
            level: PromptLevel::Warning,
            message: "更新を確認できませんでした".to_owned(),
            detail: s.error.clone().unwrap_or_default(),
            buttons: vec![CLOSE],
        }),
        UpdateState::Idle | UpdateState::Checking | UpdateState::Downloading => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(state: UpdateState) -> UpdateStatus {
        UpdateStatus {
            state,
            current_version: "2.0.2".to_owned(),
            latest_version: Some("2.0.3".to_owned()),
            release_url: String::new(),
            progress: None,
            error: None,
            last_checked: None,
            install_blocked: None,
        }
    }

    fn actions(p: &UpdatePrompt) -> Vec<PromptAction> {
        p.buttons.iter().map(|(a, _)| *a).collect()
    }

    #[test]
    fn 新しいバージョンがあれば更新するかを尋ねる() {
        let p = update_prompt("DeskTick", &status(UpdateState::Available)).unwrap();
        assert_eq!(p.level, PromptLevel::Info);
        assert_eq!(p.message, "DeskTick v2.0.3 があります（現在 v2.0.2）");
        assert_eq!(
            p.detail,
            "更新すると、exeを新しいバージョンに差し替えます。設定（config.json）はそのまま引き継ぎます。"
        );
        assert_eq!(
            actions(&p),
            [PromptAction::Install, PromptAction::OpenRelease, PromptAction::Close]
        );
    }

    #[test]
    fn 前回の失敗と自動で更新できない理由を添える() {
        let s = UpdateStatus {
            error: Some("書き込めません".to_owned()),
            install_blocked: Some("フォルダーに書き込めません".to_owned()),
            ..status(UpdateState::Available)
        };
        let p = update_prompt("DeskTick", &s).unwrap();
        assert_eq!(
            p.detail.lines().collect::<Vec<_>>(),
            [
                "前回の更新に失敗しました: 書き込めません",
                "更新すると、exeを新しいバージョンに差し替えます。設定（config.json）はそのまま引き継ぎます。",
                "フォルダーに書き込めません",
            ]
        );
        assert_eq!(actions(&p), [PromptAction::OpenRelease, PromptAction::Close]);
    }

    #[test]
    fn ダウンロードが済んだら再起動するかを尋ねる() {
        let p = update_prompt("DeskTick", &status(UpdateState::Ready)).unwrap();
        assert_eq!(p.message, "DeskTick v2.0.3 に更新しました");
        assert_eq!(actions(&p), [PromptAction::Restart, PromptAction::Close]);
    }

    #[test]
    fn 最新か確認に失敗したら知らせるだけ() {
        let latest = update_prompt("DeskTick", &status(UpdateState::Latest)).unwrap();
        assert_eq!(latest.message, "最新のバージョン (v2.0.2) です");
        assert_eq!(actions(&latest), [PromptAction::Close]);

        let s = UpdateStatus {
            error: Some("つながりません".to_owned()),
            ..status(UpdateState::Error)
        };
        let error = update_prompt("DeskTick", &s).unwrap();
        assert_eq!(error.level, PromptLevel::Warning);
        assert_eq!(error.detail, "つながりません");
        assert_eq!(actions(&error), [PromptAction::Close]);
    }

    #[test]
    fn 途中の状態では出さない() {
        for state in [UpdateState::Idle, UpdateState::Checking, UpdateState::Downloading] {
            assert_eq!(update_prompt("DeskTick", &status(state)), None);
        }
    }

    #[test]
    fn 押されたボタンからすることを決める() {
        let p = update_prompt("DeskTick", &status(UpdateState::Available)).unwrap();
        assert_eq!(p.action_at(0), PromptAction::Install);
        assert_eq!(p.action_at(1), PromptAction::OpenRelease);
        assert_eq!(p.action_at(3), PromptAction::Close);
    }
}
