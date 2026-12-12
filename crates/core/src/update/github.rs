use std::collections::BTreeMap;

use serde_json::Value;
use url::Url;

use crate::net::UrlPolicy;
use crate::version::Version;

pub const LATEST_RELEASE_API: &str = "https://api.github.com/repos/melpwill/DeskTick/releases/latest";
pub const RELEASES_PAGE: &str = "https://github.com/melpwill/DeskTick/releases";
pub const RELEASES_FEED: &str = "https://github.com/melpwill/DeskTick/releases.atom";
const DOWNLOAD_PREFIX: &str = "https://github.com/melpwill/DeskTick/releases/download/";

const ALLOWED_HOSTS: [&str; 4] = [
    "api.github.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

/// HTTPSで、GitHubの決まったホストの既定ポートだけを許可する
#[derive(Debug, Clone, Copy, Default)]
pub struct GitHubPolicy;

impl UrlPolicy for GitHubPolicy {
    fn allows(&self, url: &Url) -> bool {
        url.scheme() == "https"
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && url.host_str().is_some_and(|h| ALLOWED_HOSTS.contains(&h))
    }
}

fn is_allowed(url: &str) -> bool {
    Url::parse(url).is_ok_and(|u| GitHubPolicy.allows(&u))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub url: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: Version,
    pub page_url: String,
    pub assets: BTreeMap<String, ReleaseAsset>,
}

/// このリポジトリのリリース配下のURLなら返す
fn repo_url<'a>(v: Option<&'a Value>, prefix: &str) -> Option<&'a str> {
    v.and_then(Value::as_str)
        .filter(|u| u.starts_with(prefix) && is_allowed(u))
}

fn parse_asset(a: &Value) -> Option<(String, ReleaseAsset)> {
    let name = a.get("name")?.as_str()?;
    let size = a.get("size")?.as_u64().filter(|&n| n > 0)?;
    let url = repo_url(a.get("browser_download_url"), DOWNLOAD_PREFIX)?;
    Some((
        name.to_owned(),
        ReleaseAsset {
            url: url.to_owned(),
            size,
        },
    ))
}

/// GitHub APIの最新リリースの応答から、更新に必要な情報を取り出す
#[must_use]
pub fn parse_release(body: &[u8]) -> Option<ReleaseInfo> {
    let json: Value = serde_json::from_slice(body).ok()?;
    let published = [json.get("draft"), json.get("prerelease")]
        .iter()
        .all(|flag| flag.and_then(Value::as_bool) == Some(false));
    if !published {
        return None;
    }
    let version = json.get("tag_name")?.as_str()?.parse().ok()?;
    let assets = json
        .get("assets")
        .and_then(Value::as_array)
        .map(|xs| xs.iter().filter_map(parse_asset).collect())
        .unwrap_or_default();
    let page_url = repo_url(json.get("html_url"), &format!("{RELEASES_PAGE}/")).unwrap_or(RELEASES_PAGE);
    Some(ReleaseInfo {
        version,
        page_url: page_url.to_owned(),
        assets,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const DL: &str = "https://github.com/melpwill/DeskTick/releases/download/v1.2.3";

    fn release(overrides: &Value) -> Vec<u8> {
        let mut r = json!({
            "draft": false,
            "prerelease": false,
            "tag_name": "v1.2.3",
            "html_url": "https://github.com/melpwill/DeskTick/releases/tag/v1.2.3",
            "assets": [
                { "name": "DeskTick.exe", "size": 100, "browser_download_url": format!("{DL}/DeskTick.exe") },
            ],
        });
        r.as_object_mut()
            .unwrap()
            .extend(overrides.as_object().unwrap().clone());
        serde_json::to_vec(&r).unwrap()
    }

    #[test]
    fn 定数は同じリポジトリを指す() {
        assert!(LATEST_RELEASE_API.ends_with("/repos/melpwill/DeskTick/releases/latest"));
        assert_eq!(RELEASES_FEED, format!("{RELEASES_PAGE}.atom"));
        assert_eq!(DOWNLOAD_PREFIX, format!("{RELEASES_PAGE}/download/"));
        assert!(is_allowed(LATEST_RELEASE_API));
    }

    #[test]
    fn httpsで許可したホストの既定ポートだけを許可する() {
        for ok in [
            "https://api.github.com/x",
            "https://GITHUB.com:443/x",
            "https://release-assets.githubusercontent.com/x",
        ] {
            assert!(is_allowed(ok), "{ok}");
        }
        for ng in [
            "http://github.com/x",
            "https://github.com:8443/x",
            "https://user@github.com/x",
            "https://user:pass@github.com/x",
            "https://evil.com/x",
            "https://github.com.evil.com/x",
            "not a url",
        ] {
            assert!(!is_allowed(ng), "{ng}");
        }
    }

    #[test]
    fn 正しいリリースを読む() {
        let r = parse_release(&release(&json!({}))).unwrap();
        assert_eq!(r.version.to_string(), "1.2.3");
        assert_eq!(r.page_url, "https://github.com/melpwill/DeskTick/releases/tag/v1.2.3");
        assert_eq!(
            r.assets.get("DeskTick.exe"),
            Some(&ReleaseAsset {
                url: format!("{DL}/DeskTick.exe"),
                size: 100
            })
        );
    }

    #[test]
    fn 下書き_プレリリース_読めないバージョンや形式は読まない() {
        for o in [
            json!({ "draft": true }),
            json!({ "prerelease": true }),
            json!({ "prerelease": null }),
            json!({ "tag_name": "v1.2" }),
            json!({ "tag_name": 1 }),
        ] {
            assert_eq!(parse_release(&release(&o)), None, "{o}");
        }
        assert_eq!(parse_release(b"{"), None);
        assert_eq!(parse_release(br#"{"draft":false,"prerelease":false}"#), None);
    }

    #[test]
    fn 不正な添付ファイルは除き_リリースページは別の場所なら既定にする() {
        let r = parse_release(&release(&json!({
            "html_url": "https://evil.com/",
            "assets": [
                { "name": "a", "size": 0, "browser_download_url": format!("{DL}/a") },
                { "name": "b", "size": 1, "browser_download_url": "https://evil.com/b" },
                { "name": 1, "size": 1, "browser_download_url": format!("{DL}/c") },
                { "name": "d", "browser_download_url": format!("{DL}/d") },
                { "name": "e", "size": 1 },
                { "size": 1, "browser_download_url": format!("{DL}/f") },
                { "name": "ok", "size": 1, "browser_download_url": format!("{DL}/ok") },
            ],
        })))
        .unwrap();
        assert_eq!(r.page_url, RELEASES_PAGE);
        assert_eq!(r.assets.keys().collect::<Vec<_>>(), ["ok"]);
        let no_assets = parse_release(&release(&json!({ "assets": "x" }))).unwrap();
        assert!(no_assets.assets.keys().next().is_none());
    }
}
