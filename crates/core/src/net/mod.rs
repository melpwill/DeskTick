mod client;

use std::time::Duration;

use url::Url;

pub use client::BlockingHttpClient;

pub const MAX_REDIRECTS: usize = 5;
pub const USER_AGENT: &str = "DeskTick-Updater";

/// 接続してよいURLの決まり
pub trait UrlPolicy: Send + Sync {
    fn allows(&self, url: &Url) -> bool;

    fn allows_plain_http(&self) -> bool {
        false
    }
}

/// HTTPSで、決まりが許可したURLか
#[must_use]
pub fn is_permitted(policy: &dyn UrlPolicy, url: &Url) -> bool {
    (url.scheme() == "https" || policy.allows_plain_http()) && policy.allows(url)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HttpRequest<'a> {
    pub url: &'a str,
    pub max_bytes: u64,
    pub accept: &'a str,
    pub timeout: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HttpError {
    #[error("許可されていないURLです: {0}")]
    NotAllowed(String),
    #[error("許可されていない転送先です: {0}")]
    RedirectNotAllowed(String),
    #[error("転送が多すぎます")]
    TooManyRedirects,
    #[error("GitHubへのアクセスが一時的に制限されています。しばらくしてから試してください")]
    RateLimited,
    #[error("サーバーがエラーを返しました (HTTP {0})")]
    Status(u16),
    #[error("想定より大きなファイルです")]
    TooLarge,
    #[error("通信がタイムアウトしました")]
    Timeout,
    #[error("通信に失敗しました: {0}")]
    Transport(String),
}

impl HttpError {
    /// 200以外の状態コードをエラーにする
    #[must_use]
    pub const fn from_status(status: u16) -> Self {
        match status {
            403 | 429 => Self::RateLimited,
            other => Self::Status(other),
        }
    }
}

pub trait HttpClient {
    /// GETして本文を返す。`on_progress`には、それまでに受け取ったバイト数を渡す
    ///
    /// # Errors
    ///
    /// 許可されていないURL・転送、200以外の応答、上限を超える大きさ、タイムアウト、通信の失敗でエラーを返す
    fn get(&self, req: &HttpRequest<'_>, on_progress: &mut dyn FnMut(u64)) -> Result<Vec<u8>, HttpError>;
}

/// 進み具合を使わないときに渡す
pub const fn ignore_progress(_received: u64) {}

/// `count`回目の転送で`url`へ進んでよいか
///
/// # Errors
///
/// 回数が多すぎるか、許可されていない転送先ならエラーを返す
pub fn check_redirect(policy: &dyn UrlPolicy, count: usize, url: &Url) -> Result<(), HttpError> {
    if count > MAX_REDIRECTS {
        Err(HttpError::TooManyRedirects)
    } else if is_permitted(policy, url) {
        Ok(())
    } else {
        Err(HttpError::RedirectNotAllowed(url.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct OnlyExample;

    impl UrlPolicy for OnlyExample {
        fn allows(&self, url: &Url) -> bool {
            url.host_str() == Some("example.com")
        }
    }

    #[test]
    fn 転送は上限の回数まで許可した先だけにたどる() {
        let ok = Url::parse("https://example.com/a").unwrap();
        let ng = Url::parse("https://evil.example/a").unwrap();
        assert_eq!(check_redirect(&OnlyExample, 1, &ok), Ok(()));
        assert_eq!(check_redirect(&OnlyExample, MAX_REDIRECTS, &ok), Ok(()));
        assert_eq!(
            check_redirect(&OnlyExample, MAX_REDIRECTS + 1, &ok),
            Err(HttpError::TooManyRedirects)
        );
        assert_eq!(
            check_redirect(&OnlyExample, 1, &ng),
            Err(HttpError::RedirectNotAllowed(ng.to_string()))
        );
    }

    #[test]
    fn 許可した先でもhttpsでなければたどらない() {
        let plain = Url::parse("http://example.com/a").unwrap();
        assert!(!is_permitted(&OnlyExample, &plain));
        assert_eq!(
            check_redirect(&OnlyExample, 1, &plain),
            Err(HttpError::RedirectNotAllowed(plain.to_string()))
        );
    }

    #[test]
    fn 回数制限の応答は利用者向けの文言にする() {
        assert_eq!(HttpError::from_status(403), HttpError::RateLimited);
        assert_eq!(HttpError::from_status(429), HttpError::RateLimited);
        assert_eq!(
            HttpError::from_status(404).to_string(),
            "サーバーがエラーを返しました (HTTP 404)"
        );
    }
}
