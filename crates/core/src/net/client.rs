use std::error::Error;
use std::io::{self, Read};
use std::sync::Arc;

use reqwest::blocking::Client;
use reqwest::header::{ACCEPT, CACHE_CONTROL};
use reqwest::redirect;
use url::Url;

#[cfg(test)]
use super::ignore_progress;
use super::{HttpClient, HttpError, HttpRequest, USER_AGENT, UrlPolicy, check_redirect, is_permitted};

const READ_CHUNK_BYTES: usize = 64 * 1024;

/// 許可したURLだけをたどるHTTPSクライアント
///
/// 内部で非同期ランタイムを使うため、非同期のタスクの中ではなく、専用のスレッドから呼ぶ
#[derive(Debug)]
pub struct BlockingHttpClient<P> {
    client: Client,
    policy: Arc<P>,
}

impl<P: UrlPolicy + 'static> BlockingHttpClient<P> {
    /// # Errors
    ///
    /// TLSの初期化などに失敗するとエラーを返す
    pub fn new(policy: P) -> Result<Self, HttpError> {
        let policy = Arc::new(policy);
        let for_redirect = Arc::clone(&policy);
        Client::builder()
            .user_agent(USER_AGENT)
            .redirect(redirect::Policy::custom(move |attempt| {
                match check_redirect(for_redirect.as_ref(), attempt.previous().len(), attempt.url()) {
                    Ok(()) => attempt.follow(),
                    Err(e) => attempt.error(e),
                }
            }))
            .build()
            .map(|client| Self { client, policy })
            .map_err(HttpError::from)
    }
}

impl<P: UrlPolicy> HttpClient for BlockingHttpClient<P> {
    fn get(&self, req: &HttpRequest<'_>, on_progress: &mut dyn FnMut(u64)) -> Result<Vec<u8>, HttpError> {
        let url = Url::parse(req.url)
            .ok()
            .filter(|u| is_permitted(self.policy.as_ref(), u))
            .ok_or_else(|| HttpError::NotAllowed(req.url.to_owned()))?;
        let res = self
            .client
            .get(url)
            .header(ACCEPT, req.accept)
            .header(CACHE_CONTROL, "no-store")
            .timeout(req.timeout)
            .send()
            .map_err(HttpError::from)?;
        let status = res.status().as_u16();
        if status != 200 {
            return Err(HttpError::from_status(status));
        }
        if res.content_length().is_some_and(|n| n > req.max_bytes) {
            return Err(HttpError::TooLarge);
        }
        read_limited(res, req.max_bytes, on_progress)
    }
}

/// 上限を超えないように本文を読む
fn read_limited(mut body: impl Read, max_bytes: u64, on_progress: &mut dyn FnMut(u64)) -> Result<Vec<u8>, HttpError> {
    let mut data = Vec::new();
    let mut buf = vec![0u8; READ_CHUNK_BYTES];
    loop {
        let n = body.read(&mut buf).map_err(|e| from_io(&e))?;
        let Some(chunk) = buf.get(..n).filter(|c| !c.is_empty()) else {
            return Ok(data);
        };
        let received = u64::try_from(data.len() + chunk.len()).unwrap_or(u64::MAX);
        if received > max_bytes {
            return Err(HttpError::TooLarge);
        }
        data.extend_from_slice(chunk);
        on_progress(received);
    }
}

impl From<reqwest::Error> for HttpError {
    fn from(e: reqwest::Error) -> Self {
        from_reqwest(&e)
    }
}

/// 転送の判定で返したエラーはそのまま取り出し、それ以外は利用者向けのエラーにする
fn from_reqwest(e: &reqwest::Error) -> HttpError {
    std::iter::successors(Some(e as &(dyn Error + 'static)), |&x| x.source())
        .find_map(|x| x.downcast_ref::<HttpError>().cloned())
        .unwrap_or_else(|| {
            if e.is_timeout() {
                HttpError::Timeout
            } else {
                HttpError::Transport(e.to_string())
            }
        })
}

fn from_io(e: &io::Error) -> HttpError {
    let timed_out = e.kind() == io::ErrorKind::TimedOut
        || e.get_ref()
            .and_then(|inner| inner.downcast_ref::<reqwest::Error>())
            .is_some_and(reqwest::Error::is_timeout);
    if timed_out {
        HttpError::Timeout
    } else {
        HttpError::Transport(e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread;
    use std::time::Duration;

    /// 127.0.0.1だけを、HTTPでも許可する
    struct Local;

    impl UrlPolicy for Local {
        fn allows(&self, url: &Url) -> bool {
            url.host_str() == Some("127.0.0.1")
        }

        fn allows_plain_http(&self) -> bool {
            true
        }
    }

    enum Reply {
        Raw(String),
        Sleep(Duration),
    }

    /// パスごとに決まった応答を返すHTTPサーバーを立て、ベースURLを返す
    fn serve(reply: fn(&str, &str) -> Reply) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let base_for_thread = base.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let base = base_for_thread.clone();
                thread::spawn(move || respond(stream, &base, reply));
            }
        });
        base
    }

    fn respond(mut stream: TcpStream, base: &str, reply: fn(&str, &str) -> Reply) {
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut request_line = String::new();
        reader.read_line(&mut request_line).unwrap();
        let path = request_line.split_whitespace().nth(1).unwrap_or("/").to_owned();
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap() > 2 {
            line.clear();
        }
        match reply(&path, base) {
            Reply::Raw(text) => {
                let _ = stream.write_all(text.as_bytes());
            }
            Reply::Sleep(d) => thread::sleep(d),
        }
    }

    fn ok(body: &str) -> Reply {
        Reply::Raw(format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        ))
    }

    fn redirect_to(location: &str) -> Reply {
        Reply::Raw(format!(
            "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        ))
    }

    fn routes(path: &str, base: &str) -> Reply {
        match path {
            "/ok" => ok("hello"),
            "/redirect" => redirect_to(&format!("{base}/ok")),
            "/redirect-away" => redirect_to("http://example.com/ok"),
            "/loop" => redirect_to(&format!("{base}/loop")),
            "/forbidden" => {
                Reply::Raw("HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into())
            }
            "/missing" => Reply::Raw("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()),
            "/declared-large" => {
                Reply::Raw("HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\n".into())
            }
            "/undeclared-large" => Reply::Raw(format!(
                "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{}",
                "x".repeat(100)
            )),
            "/truncated" => {
                Reply::Raw("HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\nshort".into())
            }
            _ => Reply::Sleep(Duration::from_secs(3)),
        }
    }

    fn get(base: &str, path: &str, max_bytes: u64) -> Result<Vec<u8>, HttpError> {
        let client = BlockingHttpClient::new(Local).unwrap();
        let url = format!("{base}{path}");
        let req = HttpRequest {
            url: &url,
            max_bytes,
            accept: "application/octet-stream",
            timeout: Duration::from_millis(500),
        };
        client.get(&req, &mut ignore_progress)
    }

    #[test]
    fn 本文を返し_受け取ったバイト数を知らせる() {
        let base = serve(routes);
        let client = BlockingHttpClient::new(Local).unwrap();
        let url = format!("{base}/ok");
        let req = HttpRequest {
            url: &url,
            max_bytes: 5,
            accept: "text/plain",
            timeout: Duration::from_secs(5),
        };
        let mut progress = Vec::new();
        assert_eq!(client.get(&req, &mut |n| progress.push(n)).unwrap(), b"hello");
        assert_eq!(progress.last(), Some(&5));
    }

    #[test]
    fn 許可したurlへの転送だけをたどる() {
        let base = serve(routes);
        assert_eq!(get(&base, "/redirect", 100).unwrap(), b"hello");
        assert_eq!(
            get(&base, "/redirect-away", 100),
            Err(HttpError::RedirectNotAllowed("http://example.com/ok".into()))
        );
        assert_eq!(get(&base, "/loop", 100), Err(HttpError::TooManyRedirects));
    }

    #[test]
    fn 許可していないurlには接続しない() {
        let client = BlockingHttpClient::new(Local).unwrap();
        for url in ["http://localhost/", "not a url"] {
            let req = HttpRequest {
                url,
                max_bytes: 1,
                accept: "*/*",
                timeout: Duration::from_secs(1),
            };
            assert_eq!(
                client.get(&req, &mut ignore_progress),
                Err(HttpError::NotAllowed(url.into()))
            );
        }
    }

    #[test]
    fn 二百以外の応答はエラーにする() {
        let base = serve(routes);
        assert_eq!(get(&base, "/forbidden", 100), Err(HttpError::RateLimited));
        assert_eq!(get(&base, "/missing", 100), Err(HttpError::Status(404)));
    }

    #[test]
    fn 上限より大きな本文は読まない() {
        let base = serve(routes);
        assert_eq!(get(&base, "/declared-large", 10), Err(HttpError::TooLarge));
        assert_eq!(get(&base, "/undeclared-large", 10), Err(HttpError::TooLarge));
    }

    #[test]
    fn 応答がなければタイムアウトにする() {
        let base = serve(routes);
        assert_eq!(get(&base, "/slow", 100), Err(HttpError::Timeout));
    }

    #[test]
    fn 接続できない_途中で切れたときは通信の失敗にする() {
        let base = serve(routes);
        assert!(matches!(get(&base, "/truncated", 1000), Err(HttpError::Transport(_))));
        // Windowsは閉じたポートへの接続を拒否するまで約2秒かかるので、タイムアウトを長くする
        let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let url = format!("http://127.0.0.1:{closed}/ok");
        let req = HttpRequest {
            url: &url,
            max_bytes: 100,
            accept: "*/*",
            timeout: Duration::from_secs(10),
        };
        let client = BlockingHttpClient::new(Local).unwrap();
        assert!(matches!(
            client.get(&req, &mut ignore_progress),
            Err(HttpError::Transport(_))
        ));
    }

    #[test]
    fn 読み取りのタイムアウトはタイムアウトにする() {
        let timed_out = io::Error::from(io::ErrorKind::TimedOut);
        assert_eq!(from_io(&timed_out), HttpError::Timeout);
    }
}
