//! UTC timestamps and the 100 ns tick encodings used by the pipe protocol.
//!
//! `Created` process identity is .NET-style ticks: 100 ns intervals since 0001-01-01 UTC, sent as a decimal
//! string because the value exceeds 2^53. Timestamps are ISO 8601 with an explicit `+00:00` offset and at most
//! seven fractional digits, as the contract fixtures require.

use chrono::{DateTime, TimeZone, Utc};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Ticks between 0001-01-01 and 1601-01-01 (the Windows FILETIME epoch).
pub const FILETIME_EPOCH_TICKS: i64 = 504_911_232_000_000_000;
/// Ticks between 0001-01-01 and 1970-01-01 (the Unix epoch).
pub const UNIX_EPOCH_TICKS: i64 = 621_355_968_000_000_000;

/// A UTC instant with 100 ns resolution.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(DateTime<Utc>);

impl Timestamp {
    pub fn now() -> Self {
        Self(Utc::now())
    }

    pub fn from_datetime(value: DateTime<Utc>) -> Self {
        Self(value)
    }

    pub fn datetime(&self) -> DateTime<Utc> {
        self.0
    }

    /// Parses an RFC 3339 timestamp (used by tests and fixtures).
    pub fn parse(text: &str) -> Option<Self> {
        DateTime::parse_from_rfc3339(text)
            .ok()
            .map(|d| Self(d.with_timezone(&Utc)))
    }

    pub fn from_unix_millis(ms: i64) -> Self {
        Self(Utc.timestamp_millis_opt(ms).single().unwrap_or_default())
    }

    pub fn unix_millis(&self) -> i64 {
        self.0.timestamp_millis()
    }

    pub fn unix_seconds(&self) -> i64 {
        self.0.timestamp()
    }

    /// Seconds (with fraction) from `earlier` to `self`.
    pub fn seconds_since(&self, earlier: Timestamp) -> f64 {
        let delta = self.0 - earlier.0;
        delta
            .num_microseconds()
            .map(|us| us as f64 / 1e6)
            .unwrap_or_else(|| delta.num_milliseconds() as f64 / 1e3)
    }

    pub fn add_seconds(&self, seconds: f64) -> Self {
        Self(self.0 + chrono::Duration::microseconds((seconds * 1e6).round() as i64))
    }

    /// 100 ns ticks since 0001-01-01 UTC.
    pub fn ticks(&self) -> i64 {
        let nanos = self.0.timestamp_subsec_nanos() as i64;
        UNIX_EPOCH_TICKS + self.0.timestamp() * 10_000_000 + nanos / 100
    }

    pub fn from_ticks(ticks: i64) -> Self {
        let since_unix = ticks - UNIX_EPOCH_TICKS;
        let seconds = since_unix.div_euclid(10_000_000);
        let nanos = (since_unix.rem_euclid(10_000_000) * 100) as u32;
        Self(
            Utc.timestamp_opt(seconds, nanos)
                .single()
                .unwrap_or_default(),
        )
    }

    /// Contract format: `2026-01-01T01:00:01.1234567+00:00` (fraction omitted when zero).
    pub fn to_contract_string(&self) -> String {
        let ticks_fraction = self.0.timestamp_subsec_nanos() / 100;
        if ticks_fraction == 0 {
            self.0.format("%Y-%m-%dT%H:%M:%S+00:00").to_string()
        } else {
            format!(
                "{}.{:07}+00:00",
                self.0.format("%Y-%m-%dT%H:%M:%S"),
                ticks_fraction
            )
        }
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
    }

    #[test]
    fn filetime_epoch() {
        assert_eq!(
            Timestamp::from_ticks(filetime_to_ticks(0)).to_contract_string(),
            "1601-01-01T00:00:00+00:00"
        );
    }
}
