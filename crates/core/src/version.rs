use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

/// バージョンとして読めない文字列
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("バージョンの形式が不正です: {0:?}")]
pub struct ParseVersionError(String);

const MAX_DIGITS: usize = 9;

/// "0"または先頭が0でない9桁までの数字を読む
fn component(s: &str) -> Option<u32> {
    let well_formed = (1..=MAX_DIGITS).contains(&s.len())
        && s.bytes().all(|b| b.is_ascii_digit())
        && (s == "0" || !s.starts_with('0'));
    well_formed.then(|| s.parse().ok()).flatten()
}

impl FromStr for Version {
    type Err = ParseVersionError;

    /// "1.2.3"または"v1.2.3"を読む
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let mut parts = s.strip_prefix('v').unwrap_or(s).split('.').map(component);
        match (parts.next(), parts.next(), parts.next(), parts.next()) {
            (Some(Some(major)), Some(Some(minor)), Some(Some(patch)), None) => Ok(Self {
                major,
                minor,
                patch,
            }),
            _ => Err(ParseVersionError(s.to_owned())),
        }
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[must_use]
pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (candidate.parse::<Version>(), current.parse::<Version>()) {
        (Ok(a), Ok(b)) => a > b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn v(major: u32, minor: u32, patch: u32) -> Version {
        Version {
            major,
            minor,
            patch,
        }
    }

    #[test]
    fn 先頭のvの有無にかかわらず読む() {
        assert_eq!("1.2.3".parse(), Ok(v(1, 2, 3)));
        assert_eq!("v10.0.999999999".parse(), Ok(v(10, 0, 999_999_999)));
    }

    #[test]
    fn 付加情報や先頭の0や10桁以上は読まない() {
        for s in [
            "1.2",
            "1.2.3.4",
            "1.2.3-beta",
            "01.2.3",
            "1.2.1234567890",
            "V1.2.3",
            "",
            "1..3",
        ] {
            assert!(s.parse::<Version>().is_err(), "{s}");
        }
    }

    #[test]
    fn 数字の大きさで比べる() {
        assert!(v(1, 10, 0) > v(1, 9, 9));
        assert!(v(2, 0, 0) > v(1, 99, 99));
        assert_eq!(v(1, 2, 3).to_string(), "1.2.3");
    }

    #[test]
    fn 新しいときだけtrueにする() {
        assert!(is_newer("v1.2.4", "1.2.3"));
        assert!(!is_newer("1.2.3", "1.2.3"));
        assert!(!is_newer("1.2.2", "1.2.3"));
        assert!(!is_newer("bad", "1.2.3"));
        assert!(!is_newer("1.2.4", "bad"));
    }
}
