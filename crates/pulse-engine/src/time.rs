//! UTC timestamps and the 100 ns tick encodings used by the pipe protocol.
//!
//! `Created` process identity is .NET-style ticks: 100 ns intervals since 0001-01-01 UTC, sent as a decimal
//! string because the value exceeds 2^53. Timestamps are ISO 8601 with an explicit `+00:00` offset and at most
//! seven fractional digits, as the contract fixtures require. A [`Timestamp`] is stored as those ticks.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::time::{SystemTime, UNIX_EPOCH};

/// Ticks between 0001-01-01 and 1601-01-01 (the Windows FILETIME epoch).
pub const FILETIME_EPOCH_TICKS: i64 = 504_911_232_000_000_000;
/// Ticks between 0001-01-01 and 1970-01-01 (the Unix epoch).
pub const UNIX_EPOCH_TICKS: i64 = 621_355_968_000_000_000;
const TICKS_PER_SECOND: i64 = 10_000_000;
const TICKS_PER_DAY: i64 = 86_400 * TICKS_PER_SECOND;

/// A UTC instant with 100 ns resolution.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(i64);

/// Days since 1970-01-01 for a proleptic Gregorian date (H. Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

impl Timestamp {
    pub fn now() -> Self {
        Self::from_system_time(SystemTime::now())
    }

    pub fn from_system_time(t: SystemTime) -> Self {
        let ticks = match t.duration_since(UNIX_EPOCH) {
            Ok(d) => (d.as_nanos() / 100) as i64,
            Err(e) => -((e.duration().as_nanos() / 100) as i64),
        };
        Self(UNIX_EPOCH_TICKS + ticks)
    }

    /// 100 ns ticks since 0001-01-01 UTC.
    pub fn ticks(&self) -> i64 {
        self.0
    }

    pub fn from_ticks(ticks: i64) -> Self {
        Self(ticks)
    }

    pub fn from_unix_millis(ms: i64) -> Self {
        Self(UNIX_EPOCH_TICKS + ms * 10_000)
    }

    pub fn unix_millis(&self) -> i64 {
        (self.0 - UNIX_EPOCH_TICKS).div_euclid(10_000)
    }

    pub fn unix_seconds(&self) -> i64 {
        (self.0 - UNIX_EPOCH_TICKS).div_euclid(TICKS_PER_SECOND)
    }

    /// Seconds (with fraction) from `earlier` to `self`.
    pub fn seconds_since(&self, earlier: Timestamp) -> f64 {
        (self.0 - earlier.0) as f64 / TICKS_PER_SECOND as f64
    }

    pub fn add_seconds(&self, seconds: f64) -> Self {
        Self(self.0 + (seconds * TICKS_PER_SECOND as f64).round() as i64)
    }

    fn parts(&self) -> [i64; 7] {
        let since_unix = self.0 - UNIX_EPOCH_TICKS;
        let days = since_unix.div_euclid(TICKS_PER_DAY);
        let rest = since_unix.rem_euclid(TICKS_PER_DAY);
        let (y, m, d) = civil_from_days(days);
        let seconds = rest / TICKS_PER_SECOND;
        [
            y,
            m,
            d,
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60,
            rest % TICKS_PER_SECOND,
        ]
    }

    /// Contract format: `2026-01-01T01:00:01.1234567+00:00` (fraction omitted when zero).
    pub fn to_contract_string(&self) -> String {
        let [y, mo, d, h, mi, s, f] = self.parts();
        if f == 0 {
            format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}+00:00")
        } else {
            format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}.{f:07}+00:00")
        }
    }

    /// `yyyyMMddHHmmss`, used to name quarantined files.
    pub fn compact_stamp(&self) -> String {
        let [y, mo, d, h, mi, s, _] = self.parts();
        format!("{y:04}{mo:02}{d:02}{h:02}{mi:02}{s:02}")
    }

    /// Parses `YYYY-MM-DDTHH:MM:SS[.fraction](Z|+HH:MM|-HH:MM)`.
    pub fn parse(text: &str) -> Option<Self> {
        let b = text.as_bytes();
        let num = |range: std::ops::Range<usize>| -> Option<i64> {
            text.get(range)
                .filter(|s| s.bytes().all(|c| c.is_ascii_digit()))
                .and_then(|s| s.parse().ok())
        };
        if b.len() < 20
            || b[4] != b'-'
            || b[7] != b'-'
            || !matches!(b[10], b'T' | b't' | b' ')
            || b[13] != b':'
            || b[16] != b':'
        {
            return None;
        }
        let (y, mo, d, h, mi, s) = (
            num(0..4)?,
            num(5..7)?,
            num(8..10)?,
            num(11..13)?,
            num(14..16)?,
            num(17..19)?,
        );
        if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || s > 60 {
            return None;
        }
        let mut i = 19;
        let mut fraction = 0i64;
        if b.get(i) == Some(&b'.') {
            i += 1;
            let start = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            let digits = &text[start..i];
            if digits.is_empty() {
                return None;
            }
            let seven: String = digits
                .chars()
                .chain(std::iter::repeat('0'))
                .take(7)
                .collect();
            fraction = seven.parse().ok()?;
        }
        let offset_minutes = match &text[i..] {
            "Z" | "z" => 0,
            zone if zone.len() == 6
                && (zone.starts_with('+') || zone.starts_with('-'))
                && zone.as_bytes()[3] == b':' =>
            {
                let sign = if zone.starts_with('-') { -1 } else { 1 };
                sign * (num(i + 1..i + 3)? * 60 + num(i + 4..i + 6)?)
            }
            _ => return None,
        };
        let seconds =
            days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + s - offset_minutes * 60;
        Some(Self(
            UNIX_EPOCH_TICKS + seconds * TICKS_PER_SECOND + fraction,
        ))
    }
}

/// Converts a Windows FILETIME value (100 ns since 1601) to contract ticks.
pub fn filetime_to_ticks(filetime: u64) -> i64 {
    FILETIME_EPOCH_TICKS + filetime as i64
}

impl Serialize for Timestamp {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_contract_string())
    }
}

impl<'de> Deserialize<'de> for Timestamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Timestamp::parse(&text).ok_or_else(|| serde::de::Error::custom("invalid timestamp"))
    }
}

/// Serializes an `i64` identity tick value as a decimal string (and reads either form).
pub mod ticks_string {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(value: &i64, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&value.to_string())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<i64, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Either {
            Text(String),
            Number(i64),
        }
        match Either::deserialize(deserializer)? {
            Either::Text(t) => t.parse().map_err(serde::de::Error::custom),
            Either::Number(n) => Ok(n),
        }
    }
}

/// `Option<i64>` variant of [`ticks_string`].
pub mod ticks_string_option {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(value: &Option<i64>, serializer: S) -> Result<S::Ok, S::Error> {
        match value {
            Some(v) => serializer.serialize_str(&v.to_string()),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<i64>, D::Error> {
        let value = Option::<String>::deserialize(deserializer)?;
        value
            .map(|t| t.parse().map_err(serde::de::Error::custom))
            .transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contract_format_and_ticks_round_trip() {
        let at = Timestamp::parse("2026-01-01T01:00:01Z").unwrap();
        assert_eq!(at.to_contract_string(), "2026-01-01T01:00:01+00:00");
        assert_eq!(Timestamp::from_ticks(at.ticks()), at);
        let fine = Timestamp::from_ticks(at.ticks() + 1234567);
        assert_eq!(
            fine.to_contract_string(),
            "2026-01-01T01:00:01.1234567+00:00"
        );
        // 2026-01-01T01:00:01Z in .NET ticks.
        assert_eq!(at.ticks(), 639_028_260_010_000_000);
        assert_eq!(at.unix_seconds(), 1_767_229_201);
        assert_eq!(at.compact_stamp(), "20260101010001");
    }

    #[test]
    fn parses_offsets_and_fractions() {
        let a = Timestamp::parse("2026-01-01T02:00:01.5+01:00").unwrap();
        assert_eq!(a.to_contract_string(), "2026-01-01T01:00:01.5000000+00:00");
        assert_eq!(
            Timestamp::parse("2024-02-29T23:59:59.123456789Z")
                .unwrap()
                .to_contract_string(),
            "2024-02-29T23:59:59.1234567+00:00"
        );
        for bad in [
            "2026-01-01",
            "2026-13-01T00:00:00Z",
            "2026-01-01T00:00:00",
            "2026-01-01T00:00:00.Z",
            "x026-01-01T00:00:00Z",
        ] {
            assert!(Timestamp::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn filetime_and_unix_epochs() {
        assert_eq!(
            Timestamp::from_ticks(filetime_to_ticks(0)).to_contract_string(),
            "1601-01-01T00:00:00+00:00"
        );
        assert_eq!(
            Timestamp::from_system_time(UNIX_EPOCH).to_contract_string(),
            "1970-01-01T00:00:00+00:00"
        );
        assert_eq!(Timestamp::from_unix_millis(1500).unix_millis(), 1500);
        assert_eq!(Timestamp::from_unix_millis(-1).unix_seconds(), -1);
    }
}
