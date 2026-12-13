use std::time::Duration;

use jiff::{SignedDuration, Timestamp};

/// スリープからの復帰を見分けるために起きる間隔
pub const RESUME_POLL: Duration = Duration::from_secs(30);

/// 待った時間よりPCの時刻がこれ以上進んでいたら、スリープしていたとみなす
const RESUME_GAP: SignedDuration = SignedDuration::from_mins(1);

/// waitedだけ待つあいだに、PCの時刻がbeforeからafterまで進んだとき、スリープしていたか
///
/// Windows 8以降は、待ち時間にスリープしていた時間が含まれないため、PCの時刻だけが大きく進む
/// 時計が手で進められたときも同じに見えるが、そのときも同期し直してよい
#[must_use]
pub fn slept(waited: Duration, before: Timestamp, after: Timestamp) -> bool {
    SignedDuration::try_from(waited)
        .ok()
        .and_then(|w| w.checked_add(RESUME_GAP))
        .is_some_and(|limit| after.duration_since(before) > limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(secs: i64) -> Timestamp {
        Timestamp::from_second(1_800_000_000 + secs).unwrap()
    }

    #[test]
    fn 待った時間どおりに進んでいればスリープしていない() {
        assert!(!slept(RESUME_POLL, at(0), at(30)));
        assert!(!slept(RESUME_POLL, at(0), at(90)));
    }

    #[test]
    fn 待った時間より1分を超えて進んでいればスリープしていた() {
        assert!(slept(RESUME_POLL, at(0), at(91)));
        assert!(slept(RESUME_POLL, at(0), at(8 * 60 * 60)));
    }

    #[test]
    fn 時計が戻ったときはスリープとみなさない() {
        assert!(!slept(RESUME_POLL, at(0), at(-3600)));
    }

    #[test]
    fn 待った時間が大きすぎて比べられなければスリープとみなさない() {
        assert!(!slept(Duration::MAX, at(0), at(8 * 60 * 60)));
    }
}
