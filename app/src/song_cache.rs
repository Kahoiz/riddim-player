//! How much room the songs may take that Soloist keeps, so that they need not be
//! downloaded again. Without a limit it never removes one.

use serde::{Deserialize, Serialize};

const LEAST: u32 = 1;
pub const MOST: u32 = 50;

/// In gigabytes, from 1 to 50.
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

    pub fn megabytes(self) -> u32 {
        self.0 * 1_000
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_numbers_from_1_to_50_can_be_entered() {
        for (text, gigabytes) in [
            ("2", Some(2)),
            ("50", Some(50)),
            ("51", Some(50)),
            ("0", Some(1)),
            ("007", Some(7)),
            ("99999999999999999999", Some(50)),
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
    fn a_saved_limit_stays_within_bounds() {
        for (saved, gigabytes) in [("0", 1), ("7", 7), ("4000000000", 50)] {
            let limit: CacheLimit = serde_json::from_str(saved).unwrap();
            assert_eq!(limit.gigabytes(), gigabytes);
        }
        assert_eq!(serde_json::to_string(&CacheLimit::default()).unwrap(), "2");
    }
}
