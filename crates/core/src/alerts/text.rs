use rand::Rng;
use rand::seq::IndexedRandom;

use super::model::{AlertDef, DEFAULT_ALERT_COLOR};

const EMOJI_PLACEHOLDER: &str = "{emoji}";

/// 通知のタイトルと本文
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlertText {
    pub title: String,
    pub body: String,
}

fn non_blank(xs: &[String]) -> Vec<&str> {
    xs.iter()
        .map(String::as_str)
        .filter(|s| !s.trim().is_empty())
        .collect()
}

/// タイトルとランダムに選んだ本文を作る
///
/// "{emoji}"はランダムに選んだ絵文字に置き換える。タイトルが空ならアラート名、
/// それも空なら`fallback_title`を使う
#[must_use]
pub fn alert_text<R: Rng + ?Sized>(
    alert: &AlertDef,
    fallback_title: &str,
    rng: &mut R,
) -> AlertText {
    let emoji = non_blank(&alert.emojis)
        .choose(rng)
        .copied()
        .unwrap_or_default();
    let fill = |s: &str| s.replace(EMOJI_PLACEHOLDER, emoji).trim().to_owned();
    let title = Some(fill(&alert.title))
        .filter(|t| !t.is_empty())
        .or_else(|| Some(alert.name.clone()).filter(|n| !n.is_empty()))
        .unwrap_or_else(|| fallback_title.to_owned());
    let body = non_blank(&alert.messages)
        .choose(rng)
        .map(|m| fill(m))
        .unwrap_or_default();
    AlertText { title, body }
}

/// "#rrggbb"形式の色ならそのまま、そうでなければ既定の色を返す
#[must_use]
pub fn safe_color(color: &str) -> &str {
    let is_hex_rgb = color.len() == 7
        && color.starts_with('#')
        && color.bytes().skip(1).all(|b| b.is_ascii_hexdigit());
    if is_hex_rgb {
        color
    } else {
        DEFAULT_ALERT_COLOR
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    fn rng() -> StdRng {
        StdRng::seed_from_u64(1)
    }

    #[test]
    fn タイトルと本文のemojiを置き換える() {
        let a = AlertDef {
            title: "Hi {emoji}".into(),
            messages: vec!["msg {emoji}".into()],
            emojis: vec!["🔔".into()],
            ..AlertDef::new_custom("t")
        };
        assert_eq!(
            alert_text(&a, "App", &mut rng()),
            AlertText {
                title: "Hi 🔔".into(),
                body: "msg 🔔".into()
            }
        );
    }

    #[test]
    fn タイトルが空ならアラート名_それも空ならアプリ名を使い_本文は空にする() {
        let a = AlertDef {
            title: " {emoji} ".into(),
            messages: vec!["  ".into()],
            emojis: Vec::new(),
            ..AlertDef::new_custom("t")
        };
        let text = alert_text(&a, "App", &mut rng());
        assert_eq!(text.title, a.name);
        assert_eq!(text.body, "");
        let nameless = AlertDef {
            name: String::new(),
            ..a
        };
        assert_eq!(alert_text(&nameless, "App", &mut rng()).title, "App");
    }

    #[test]
    fn 井桁と6桁の16進数以外の色は既定の色にする() {
        assert_eq!(safe_color("#A1b2C3"), "#A1b2C3");
        for c in ["red", "#fff", "A1b2C3", "#a1b2c", "#a1b2c3d", "#ｇ1b2c3"] {
            assert_eq!(safe_color(c), DEFAULT_ALERT_COLOR, "{c}");
        }
    }
}
