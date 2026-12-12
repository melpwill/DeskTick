use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use serde::Serialize;

use crate::net::{HttpClient, HttpRequest, ignore_progress};
use crate::update::RELEASES_FEED;

/// 取得したフィードを使い回す時間
pub const CACHE_TTL: SignedDuration = SignedDuration::from_mins(10);
const TIMEOUT: Duration = Duration::from_secs(15);
const MAX_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReleaseNotesResult {
    pub feed: String,
    pub error: Option<String>,
}

/// GitHubのリリースのフィードを、しばらく使い回しながら取得する
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReleaseNotes {
    cached: Option<(Timestamp, String)>,
}

impl ReleaseNotes {
    pub fn get(&mut self, http: &impl HttpClient, now: Timestamp) -> ReleaseNotesResult {
        if let Some((at, feed)) = &self.cached
            && now.duration_since(*at) < CACHE_TTL
        {
            return ReleaseNotesResult {
                feed: feed.clone(),
                error: None,
            };
        }
        let req = HttpRequest {
            url: RELEASES_FEED,
            max_bytes: MAX_BYTES,
            accept: "application/atom+xml",
            timeout: TIMEOUT,
        };
        match http.get(&req, &mut ignore_progress) {
            Ok(body) => {
                let feed = String::from_utf8_lossy(&body).into_owned();
                self.cached = Some((now, feed.clone()));
                ReleaseNotesResult { feed, error: None }
            }
            Err(e) => ReleaseNotesResult {
                feed: String::new(),
                error: Some(e.to_string()),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::HttpError;
    use std::cell::{Cell, RefCell};

    struct Feed {
        body: RefCell<Result<Vec<u8>, HttpError>>,
        calls: Cell<usize>,
    }

    impl HttpClient for Feed {
        fn get(&self, req: &HttpRequest<'_>, on_progress: &mut dyn FnMut(u64)) -> Result<Vec<u8>, HttpError> {
            assert_eq!(req.url, RELEASES_FEED);
            on_progress(0);
            self.calls.set(self.calls.get() + 1);
            self.body.borrow().clone()
        }
    }

    fn feed(body: Result<&[u8], HttpError>) -> Feed {
        Feed {
            body: RefCell::new(body.map(<[u8]>::to_vec)),
            calls: Cell::new(0),
        }
    }

    fn t0() -> Timestamp {
        "2026-12-13T00:00:00Z".parse().unwrap()
    }

    #[test]
    fn しばらくは前回のフィードを使い回す() {
        let http = feed(Ok(b"<feed/>"));
        let mut notes = ReleaseNotes::default();
        let ok = ReleaseNotesResult {
            feed: "<feed/>".into(),
            error: None,
        };
        assert_eq!(notes.get(&http, t0()), ok);
        assert_eq!(notes.get(&http, t0() + CACHE_TTL - SignedDuration::from_secs(1)), ok);
        assert_eq!(http.calls.get(), 1);
        notes.get(&http, t0() + CACHE_TTL);
        assert_eq!(http.calls.get(), 2);
    }

    #[test]
    fn 取得できなければ理由を返し_次は取り直す() {
        let http = feed(Err(HttpError::Timeout));
        let mut notes = ReleaseNotes::default();
        assert_eq!(
            notes.get(&http, t0()),
            ReleaseNotesResult {
                feed: String::new(),
                error: Some(HttpError::Timeout.to_string())
            }
        );
        *http.body.borrow_mut() = Ok(b"<feed/>".to_vec());
        assert_eq!(notes.get(&http, t0()).feed, "<feed/>");
    }
}
