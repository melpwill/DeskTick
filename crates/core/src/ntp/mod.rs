mod client;
mod packet;
mod resume;
mod sync;

pub use client::UdpNtpClient;
pub use packet::NtpSample;
pub use resume::{RESUME_POLL, slept};
pub use sync::{NtpStatus, NtpSync, SyncTicket};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NtpError {
    #[error("サーバーが見つかりません: {0}")]
    Resolve(String),
    #[error("タイムアウト")]
    Timeout,
    #[error("不正な応答")]
    Invalid,
    #[error("サーバーに拒否されました")]
    Rejected,
    #[error("{0}")]
    Io(String),
}

pub trait NtpClient {
    /// サーバーに問い合わせ、時計のずれと往復の遅延を求める
    ///
    /// # Errors
    ///
    /// サーバーが見つからない、応答がない、応答が不正なときにエラーを返す
    fn query(&self, server: &str) -> Result<NtpSample, NtpError>;
}
