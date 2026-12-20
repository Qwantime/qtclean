//! A volume's fingerprint: what a read-only look inside it finds. A backup and an export
//! record it, so that a copy can later be compared with the volume it was taken from.
use serde::{Deserialize, Serialize};
use std::io;

/// A volume as a read-only look inside it finds it: how many entries it holds, the latest
/// change of any of them in seconds of the Docker engine's clock, the bytes of its files, and
/// the sum of the change times of all its entries. A rewrite in place of the same size shows
/// in the sum even when the engine's clock stepped back. Fingerprints taken before the sum
/// was recorded have none, and cannot be compared.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Fingerprint {
    pub entries: u64,
    pub changed: i64,
    pub bytes: u64,
    #[serde(default)]
    pub changes: Option<u64>,
}
impl std::str::FromStr for Fingerprint {
    type Err = io::Error;
    /// The four numbers as the helper prints them.
    fn from_str(said: &str) -> io::Result<Self> {
        let numbers: Vec<&str> = said.split_whitespace().collect();
        let bad = || io::Error::other(format!("Отпечаток тома не прочитан: «{}».", said.trim()));
        let [entries, changed, bytes, changes] = numbers[..] else {
            return Err(bad());
        };
        Ok(Self {
            entries: entries.parse().map_err(|_| bad())?,
            changed: changed.parse().map_err(|_| bad())?,
            bytes: bytes.parse().map_err(|_| bad())?,
            changes: Some(changes.parse().map_err(|_| bad())?),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_fingerprint_is_four_numbers_and_an_older_one_reads_without_the_sum() {
        let read: Fingerprint = "1412 1799990000 48000000 2541586000000\n".parse().unwrap();
        assert_eq!(read.changes, Some(2_541_586_000_000));
        assert!("1412 1799990000 48000000".parse::<Fingerprint>().is_err());
        let older: Fingerprint =
            serde_json::from_value(json!({"entries": 1, "changed": 2, "bytes": 3})).unwrap();
        assert_eq!(older.changes, None);
    }
}
