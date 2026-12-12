use jiff::Timestamp;

use super::NtpError;

pub(super) const PACKET_SIZE: usize = 48;
const NTP_EPOCH_OFFSET_SECS: f64 = 2_208_988_800.0;
const RECEIVE_TIMESTAMP_AT: usize = 32;
const FRACTION_PER_SEC: f64 = 4_294_967_296.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NtpSample {
    pub offset_ms: f64,
    pub rtt_ms: f64,
}

pub(super) const fn request_packet() -> [u8; PACKET_SIZE] {
    let mut p = [0u8; PACKET_SIZE];
    p[0] = 0x23;
    p
}

/// 上位と下位の半分に分ける
#[expect(clippy::cast_possible_truncation, reason = "上位・下位に分けるため、切り捨てが目的")]
const fn halves_u128(x: u128) -> (u64, u64) {
    ((x >> 64) as u64, x as u64)
}

#[expect(clippy::cast_possible_truncation, reason = "上位・下位に分けるため、切り捨てが目的")]
const fn halves_u64(x: u64) -> (u32, u32) {
    ((x >> 32) as u32, x as u32)
}

fn ntp_to_unix_ms(ntp: u64) -> f64 {
    let (secs, frac) = halves_u64(ntp);
    (f64::from(secs) - NTP_EPOCH_OFFSET_SECS) * 1000.0 + f64::from(frac) * 1000.0 / FRACTION_PER_SEC
}

fn unix_ms(t: Timestamp) -> f64 {
    t.as_duration().as_secs_f64() * 1000.0
}

pub(super) fn parse_response(buf: &[u8], sent: Timestamp, received: Timestamp) -> Result<NtpSample, NtpError> {
    // 受信時刻と送信時刻は、末尾の16バイトに並んでいる
    let stamps: [u8; 16] = buf
        .get(RECEIVE_TIMESTAMP_AT..PACKET_SIZE)
        .and_then(|s| s.try_into().ok())
        .ok_or(NtpError::Invalid)?;
    if buf.get(1) == Some(&0) {
        return Err(NtpError::Rejected);
    }
    let (receive, transmit) = halves_u128(u128::from_be_bytes(stamps));
    let (t1, t2, t3, t4) = (
        unix_ms(sent),
        ntp_to_unix_ms(receive),
        ntp_to_unix_ms(transmit),
        unix_ms(received),
    );
    Ok(NtpSample {
        offset_ms: f64::midpoint(t2 - t1, t3 - t4),
        rtt_ms: t4 - t1 - (t3 - t2),
    })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in crate::ntp) fn write_timestamp(buf: &mut [u8], at: usize, unix_ms: u64) {
        let secs = unix_ms / 1000 + 2_208_988_800;
        let frac = (unix_ms % 1000) * (1 << 32) / 1000;
        buf[at..at + 4].copy_from_slice(&u32::try_from(secs).unwrap().to_be_bytes());
        buf[at + 4..at + 8].copy_from_slice(&u32::try_from(frac).unwrap().to_be_bytes());
    }

    /// サーバーが`server_ms`に受け取り、その100ms後に送り返した応答
    pub(in crate::ntp) fn response(server_ms: u64) -> [u8; PACKET_SIZE] {
        let mut buf = [0u8; PACKET_SIZE];
        buf[0] = 0x24;
        buf[1] = 2;
        write_timestamp(&mut buf, RECEIVE_TIMESTAMP_AT, server_ms);
        write_timestamp(&mut buf, RECEIVE_TIMESTAMP_AT + 8, server_ms + 100);
        buf
    }

    fn at_ms(ms: i64) -> Timestamp {
        Timestamp::from_millisecond(ms).unwrap()
    }

    #[test]
    fn 要求パケットはクライアントからの要求にする() {
        let p = request_packet();
        assert_eq!(p[0], 0x23);
        assert!(p[1..].iter().all(|&b| b == 0));
    }

    #[test]
    fn ずれと往復の遅延を求める() {
        let sample = parse_response(&response(1_600), at_ms(1_000), at_ms(1_300)).unwrap();
        assert!((sample.offset_ms - 500.0).abs() < 0.01, "{sample:?}");
        assert!((sample.rtt_ms - 200.0).abs() < 0.01, "{sample:?}");
    }

    #[test]
    fn 短い応答と拒否は失敗にする() {
        assert_eq!(parse_response(&[0; 47], at_ms(0), at_ms(0)), Err(NtpError::Invalid));
        let mut rejected = response(0);
        rejected[1] = 0;
        assert_eq!(parse_response(&rejected, at_ms(0), at_ms(0)), Err(NtpError::Rejected));
    }
}
