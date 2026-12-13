/// 文字列をXMLのテキストとして埋め込めるようにする
#[must_use]
pub fn escape_xml(s: &str) -> String {
    s.chars().fold(String::with_capacity(s.len()), |mut out, c| {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '\'' => out.push_str("&apos;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
        out
    })
}

/// 音なし・OKボタン付きのWindowsのトーストのXML
#[must_use]
pub fn toast_xml(title: &str, body: &str) -> String {
    format!(
        concat!(
            r#"<toast activationType="foreground"><visual><binding template="ToastGeneric">"#,
            "<text>{}</text><text>{}</text>",
            r#"</binding></visual><audio silent="true"/>"#,
            r#"<actions><action content="OK" arguments="dismiss" activationType="background"/></actions></toast>"#
        ),
        escape_xml(title),
        escape_xml(body)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xmlの特殊文字をすべてエスケープする() {
        assert_eq!(
            escape_xml(r#"<a & 'b'> "c""#),
            "&lt;a &amp; &apos;b&apos;&gt; &quot;c&quot;"
        );
        assert_eq!(escape_xml("昼休み 12:00"), "昼休み 12:00");
    }

    #[test]
    fn okボタン付きで音なしのトーストを_文字列をエスケープして組み立てる() {
        let xml = toast_xml("<t>", "b&");
        assert!(xml.starts_with(r#"<toast activationType="foreground">"#));
        assert!(xml.contains("<text>&lt;t&gt;</text><text>b&amp;</text>"));
        assert!(xml.contains(r#"<audio silent="true"/>"#));
        assert!(xml.contains(r#"<action content="OK" arguments="dismiss" activationType="background"/>"#));
        assert!(xml.ends_with("</toast>"));
    }
}
