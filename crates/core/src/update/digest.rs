use std::fmt;
use std::str::FromStr;

use sha2::{Digest, Sha256};

const DIGEST_BYTES: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Sha256Digest([u8; DIGEST_BYTES]);

impl Sha256Digest {
    /// データのハッシュ値を求める
    #[must_use]
    pub fn of(data: &[u8]) -> Self {
        Self(Sha256::digest(data).into())
    }
}

/// 64文字の小文字の16進数でない文字列
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("SHA-256は64文字の小文字の16進数で指定してください")]
pub struct ParseDigestError;

const fn hex_value(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}

impl FromStr for Sha256Digest {
    type Err = ParseDigestError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (pairs, []) = s.as_bytes().as_chunks::<2>() else {
            return Err(ParseDigestError);
        };
        let bytes = pairs
            .iter()
            .map(|&[hi, lo]| hex_value(hi).zip(hex_value(lo)).map(|(h, l)| (h << 4) | l))
            .collect::<Option<Vec<u8>>>()
            .ok_or(ParseDigestError)?;
        <[u8; DIGEST_BYTES]>::try_from(bytes)
            .map(Self)
            .map_err(|_| ParseDigestError)
    }
}

impl fmt::Display for Sha256Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|b| write!(f, "{b:02x}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn 小文字の16進数で表す() {
        assert_eq!(Sha256Digest::of(b"abc").to_string(), ABC);
    }

    #[test]
    fn 文字列から読み直せる() {
        assert_eq!(ABC.parse(), Ok(Sha256Digest::of(b"abc")));
    }

    #[test]
    fn 大文字や長さ違いや16進数以外は読まない() {
        for s in [
            ABC.to_uppercase(),
            ABC[1..].to_owned(),
            format!("{ABC}0"),
            ABC.replace('a', "g"),
        ] {
            assert_eq!(s.parse::<Sha256Digest>(), Err(ParseDigestError), "{s}");
        }
    }
}
