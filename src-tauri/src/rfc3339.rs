//! 会話・設定に保存する RFC 3339 時刻。
//!
//! 時刻は chrono の `to_rfc3339()` で書いてきた形式をそのまま守る（保存済みのデータと 1 バイトも違わない）:
//! - 区切りは `T`、オフセットは `Z` ではなく `+00:00` の形（UTC も `+00:00`）。
//! - 秒の小数部は 0 なら書かず、それ以外はミリ秒・マイクロ秒・ナノ秒のうち収まる最短の桁数（3/6/9 桁）。
//!
//! 読むときは元のオフセットを残す（取り込んだ `+09:00` の時刻は `+09:00` のまま書き戻す）。

use jiff::fmt::temporal::Pieces;
use jiff::tz::Offset;
use jiff::Timestamp;
use std::fmt;

/// オフセット付きの時刻。比べるときは `instant()`（UTC の瞬間）で比べる。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rfc3339 {
    instant: Timestamp,
    offset: Offset,
}

impl Rfc3339 {
    /// 今の時刻（UTC）。
    pub fn now() -> Self {
        Self::utc(Timestamp::now())
    }

    pub fn utc(instant: Timestamp) -> Self {
        Self {
            instant,
            offset: Offset::UTC,
        }
    }

    /// RFC 3339 の文字列を読む。オフセット（`Z` か `±HH:MM`）のない時刻や、
    /// 時刻帯の注記（`[Asia/Tokyo]` など）が付いたものは受け付けない。
    pub fn parse(raw: &str) -> Option<Self> {
        let pieces = Pieces::parse(raw).ok()?;
        if pieces.time_zone_annotation().is_some() {
            return None;
        }
        let offset = pieces.offset()?.to_numeric_offset();
        let civil = pieces.date().to_datetime(pieces.time()?);
        let instant = offset.to_timestamp(civil).ok()?;
        Some(Self { instant, offset })
    }

    pub fn instant(self) -> Timestamp {
        self.instant
    }
}

/// chrono の `to_rfc3339()`（`SecondsFormat::AutoSi`、`use_z = false`）と同じ文字列を書く。
impl fmt::Display for Rfc3339 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let dt = self.offset.to_datetime(self.instant);
        let year = dt.year();
        if (0..=9999).contains(&year) {
            write!(f, "{year:04}")?;
        } else {
            write!(f, "{year:+05}")?;
        }
        write!(
            f,
            "-{:02}-{:02}T{:02}:{:02}:{:02}",
            dt.month(),
            dt.day(),
            dt.hour(),
            dt.minute(),
            dt.second()
        )?;

        match dt.subsec_nanosecond() {
            0 => {}
            nano if nano % 1_000_000 == 0 => write!(f, ".{:03}", nano / 1_000_000)?,
            nano if nano % 1_000 == 0 => write!(f, ".{:06}", nano / 1_000)?,
            nano => write!(f, ".{nano:09}")?,
        }

        // chrono と同じく分単位に丸める（RFC 3339 のオフセットは秒を持たない）
        let secs = self.offset.seconds();
        let sign = if secs < 0 { '-' } else { '+' };
        let minutes = ((secs.unsigned_abs() + 30) / 60).min(24 * 60 - 1);
        write!(f, "{sign}{:02}:{:02}", minutes / 60, minutes % 60)
    }
}

/// 今の時刻を保存用の RFC 3339 文字列で返す（旧 `chrono::Utc::now().to_rfc3339()`）。
pub fn now_rfc3339() -> String {
    Rfc3339::now().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// v3.2.13 以前（chrono）が書いた時刻。読めて、書き戻すと 1 バイトも変わらないこと。
    #[test]
    fn timestamps_written_by_chrono_round_trip_byte_for_byte() {
        for raw in [
            // Windows の `Utc::now()` は 100ns 単位なので普段はナノ秒 9 桁になる
            "2026-12-16T08:41:07.123456700+00:00",
            "2026-12-16T08:41:07.123456789+00:00",
            "2026-12-16T08:41:07.123456+00:00",
            "2026-12-16T08:41:07.123+00:00",
            "2026-12-16T08:41:07+00:00",
            // 取り込んだ会話はオフセットを保ったまま保存されてきた
            "2025-01-02T09:03:04.500+09:00",
            "2025-01-02T09:03:04-05:30",
        ] {
            let parsed = Rfc3339::parse(raw).unwrap_or_else(|| panic!("failed to parse {raw}"));
            assert_eq!(parsed.to_string(), raw);
        }
    }

    #[test]
    fn instants_compare_across_offsets() {
        let tokyo = Rfc3339::parse("2025-01-02T09:00:00+09:00").unwrap();
        let utc = Rfc3339::parse("2025-01-02T00:00:00+00:00").unwrap();
        assert_eq!(tokyo.instant(), utc.instant());
        assert_ne!(tokyo.to_string(), utc.to_string());
    }

    /// chrono が読めた別表記は、chrono が書き直したのと同じ形に整える。
    #[test]
    fn accepted_variants_normalize_like_chrono() {
        for (raw, normalized) in [
            ("2025-01-02T03:04:05Z", "2025-01-02T03:04:05+00:00"),
            ("2025-01-02t03:04:05z", "2025-01-02T03:04:05+00:00"),
            ("2025-01-02 03:04:05Z", "2025-01-02T03:04:05+00:00"),
            ("2025-01-02T03:04:05-00:00", "2025-01-02T03:04:05+00:00"),
            ("2025-01-02T03:04:05.120Z", "2025-01-02T03:04:05.120+00:00"),
            ("2025-01-02T03:04:05.1234Z", "2025-01-02T03:04:05.123400+00:00"),
        ] {
            assert_eq!(Rfc3339::parse(raw).unwrap().to_string(), normalized, "{raw}");
        }
    }

    #[test]
    fn rejects_timestamps_without_an_offset() {
        for raw in [
            "",
            "not a time",
            "2025-01-02",
            "2025-01-02T03:04:05",
            "2025-01-02T03:04:05+09:00[Asia/Tokyo]",
            "2025-13-02T03:04:05Z",
        ] {
            assert!(Rfc3339::parse(raw).is_none(), "{raw}");
        }
    }

    #[test]
    fn now_uses_the_chrono_utc_shape() {
        let now = now_rfc3339();
        assert!(now.ends_with("+00:00"), "{now}");
        assert_eq!(&now[10..11], "T");
        assert_eq!(Rfc3339::parse(&now).unwrap().to_string(), now);
    }
}
