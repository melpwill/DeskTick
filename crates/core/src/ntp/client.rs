use std::io;
use std::net::{ToSocketAddrs, UdpSocket};
use std::time::Duration;

use jiff::Timestamp;

use super::packet::{NtpSample, parse_response, request_packet};
use super::{NtpClient, NtpError};

const NTP_PORT: u16 = 123;
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);
const RECEIVE_BUFFER_BYTES: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UdpNtpClient {
    port: u16,
    timeout: Duration,
}

impl Default for UdpNtpClient {
    fn default() -> Self {
        Self {
            port: NTP_PORT,
            timeout: DEFAULT_TIMEOUT,
        }
    }
}

impl UdpNtpClient {
    #[must_use]
    pub const fn new(port: u16, timeout: Duration) -> Self {
        Self { port, timeout }
    }
}

impl From<io::Error> for NtpError {
    fn from(e: io::Error) -> Self {
        match e.kind() {
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => Self::Timeout,
            _ => Self::Io(e.to_string()),
        }
    }
}

impl NtpClient for UdpNtpClient {
    fn query(&self, server: &str) -> Result<NtpSample, NtpError> {
        let addr = (server, self.port)
            .to_socket_addrs()
            .ok()
            .and_then(|mut addrs| addrs.next())
            .ok_or_else(|| NtpError::Resolve(server.to_owned()))?;
        let local = if addr.is_ipv6() { "[::]:0" } else { "0.0.0.0:0" };
        let sent = Timestamp::now();
        let mut buf = [0u8; RECEIVE_BUFFER_BYTES];
        let n = UdpSocket::bind(local).and_then(|sock| {
            sock.set_read_timeout(Some(self.timeout))
                .and_then(|()| sock.send_to(&request_packet(), addr))
                .and_then(|_| sock.recv(&mut buf))
        })?;
        parse_response(buf.get(..n).unwrap_or_default(), sent, Timestamp::now())
    }
}

#[cfg(test)]
mod tests {
    use super::super::packet::tests::response;
    use super::*;
    use std::thread;

    /// 届いた要求に`reply`で答えるサーバーを立て、ポート番号を返す
    fn serve(reply: Option<fn() -> Vec<u8>>) -> u16 {
        serve_on("127.0.0.1:0", reply)
    }

    fn serve_on(local: &str, reply: Option<fn() -> Vec<u8>>) -> u16 {
        let sock = UdpSocket::bind(local).unwrap();
        let port = sock.local_addr().unwrap().port();
        thread::spawn(move || {
            let mut buf = [0u8; 48];
            while let Ok((_, from)) = sock.recv_from(&mut buf) {
                if let Some(reply) = reply {
                    sock.send_to(&reply(), from).unwrap();
                }
            }
        });
        port
    }

    fn now_response() -> Vec<u8> {
        let ms = u64::try_from(Timestamp::now().as_millisecond()).unwrap();
        response(ms).to_vec()
    }

    fn client(port: u16) -> UdpNtpClient {
        UdpNtpClient::new(port, Duration::from_millis(300))
    }

    #[test]
    fn サーバーとのずれを求める() {
        let sample = client(serve(Some(now_response))).query("127.0.0.1").unwrap();
        // サーバーは受け取った100ms後に返すので、ずれは約+50ms
        assert!((0.0..200.0).contains(&sample.offset_ms), "{sample:?}");
        assert!(sample.rtt_ms < 200.0, "{sample:?}");
    }

    #[test]
    fn ipv6のサーバーにも問い合わせる() {
        let port = serve_on("[::1]:0", Some(now_response));
        assert!(client(port).query("::1").is_ok());
    }

    #[test]
    fn 応答がなければタイムアウトにする() {
        assert_eq!(client(serve(None)).query("127.0.0.1"), Err(NtpError::Timeout));
    }

    #[test]
    fn 不正な応答や見つからないサーバーは失敗にする() {
        assert_eq!(
            client(serve(Some(|| vec![1, 2, 3]))).query("127.0.0.1"),
            Err(NtpError::Invalid)
        );
        assert_eq!(
            client(123).query("ntp.invalid"),
            Err(NtpError::Resolve("ntp.invalid".into()))
        );
        assert_eq!(UdpNtpClient::default(), UdpNtpClient::new(123, Duration::from_secs(5)));
    }

    #[test]
    fn 時間切れ以外の入出力の失敗はそのまま伝える() {
        assert_eq!(
            NtpError::from(io::Error::from(io::ErrorKind::WouldBlock)),
            NtpError::Timeout
        );
        assert!(matches!(NtpError::from(io::Error::other("x")), NtpError::Io(_)));
    }
}
