use super::settings::ClockSettings;

/// 設定の変更のうち、ウィンドウに反映すべきもの
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SettingsChanges {
    pub always_on_top: bool,
    pub position: bool,
}

impl SettingsChanges {
    #[must_use]
    pub fn between(prev: &ClockSettings, next: &ClockSettings) -> Self {
        Self {
            always_on_top: prev.always_on_top != next.always_on_top,
            position: prev.position != next.position,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Corner;

    #[test]
    fn 最前面と位置の変更だけを拾う() {
        let prev = ClockSettings::default();
        assert_eq!(SettingsChanges::between(&prev, &prev), SettingsChanges::default());
        let mut next = prev.clone();
        next.locale = "ja-JP".into();
        next.position.corner = Corner::BottomLeft;
        next.always_on_top = false;
        assert_eq!(
            SettingsChanges::between(&prev, &next),
            SettingsChanges {
                always_on_top: true,
                position: true
            }
        );
    }
}
