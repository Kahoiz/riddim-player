//! How much room the songs may take that Soloist keeps, so that they need not be
//! downloaded again. Without a limit it never removes one.

use serde::{Deserialize, Serialize};

const LEAST: u32 = 1;
/// What fits in the box. More is what no limit is for.
const MOST: u32 = 999;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SongCache {
    /// Kept while there is none, for when there is one again.
    pub limit: CacheLimit,
    pub is_unlimited: bool,
}

impl SongCache {
    /// As Soloist takes it, where 0 is no limit.
    pub fn megabytes(self) -> u32 {
        if self.is_unlimited {
            0
        } else {
            self.limit.0 * 1_000
        }
    }
}

/// In gigabytes, from 1 to 999.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "u32", into = "u32")]
pub struct CacheLimit(u32);

impl Default for CacheLimit {
    fn default() -> Self {
        Self(2)
    }
}

/// The nearest limit there is.
impl From<u32> for CacheLimit {
    fn from(gigabytes: u32) -> Self {
        Self(gigabytes.clamp(LEAST, MOST))
    }
}

impl From<CacheLimit> for u32 {
    fn from(limit: CacheLimit) -> Self {
        limit.0
    }
}

impl CacheLimit {
    /// Skips all but the digits. `None` if there are none.
    pub fn read(text: &str) -> Option<Self> {
        let digits: String = text.chars().filter(char::is_ascii_digit).collect();
        if digits.is_empty() {
            return None;
        }
        // Digits that are no number are too many.
        Some(digits.parse().unwrap_or(MOST).into())
    }

    pub fn gigabytes(self) -> u32 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_numbers_from_1_to_999_can_be_entered() {
        for (text, gigabytes) in [
            ("2", Some(2)),
            ("50", Some(50)),
            ("999", Some(999)),
            ("1000", Some(999)),
            ("0", Some(1)),
            ("007", Some(7)),
            ("99999999999999999999", Some(999)),
            (" 1a2 GB", Some(12)),
            ("-5", Some(5)),
            ("", None),
            ("many", None),
            ("\u{0665}\u{1f408}", None),
        ] {
            let read = CacheLimit::read(text).map(CacheLimit::gigabytes);
            assert_eq!(read, gigabytes, "{text:?}");
        }
    }

    #[test]
    fn soloist_is_told_the_limit_or_that_there_is_none() {
        let mut cache = SongCache::default();
        assert_eq!(cache.megabytes(), 2_000);
        cache.is_unlimited = true;
        assert_eq!(cache.megabytes(), 0);
    }

    #[test]
    fn a_saved_limit_stays_within_bounds() {
        for (saved, gigabytes) in [("0", 1), ("7", 7), ("4000000000", 999)] {
            let limit: CacheLimit = serde_json::from_str(saved).unwrap();
            assert_eq!(limit.gigabytes(), gigabytes);
        }
        assert_eq!(serde_json::to_string(&CacheLimit::default()).unwrap(), "2");
    }
}
