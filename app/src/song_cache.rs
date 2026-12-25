//! How much room the songs may take that Soloist keeps, so that they need not be
//! downloaded again. Without a limit it never removes one.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum CacheLimit {
    Gigabyte1,
    #[default]
    Gigabytes2,
    Gigabytes5,
    Gigabytes10,
    Unlimited,
}

impl CacheLimit {
    pub const ALL: [(Self, &str); 5] = [
        (Self::Gigabyte1, "1 GB"),
        (Self::Gigabytes2, "2 GB"),
        (Self::Gigabytes5, "5 GB"),
        (Self::Gigabytes10, "10 GB"),
        (Self::Unlimited, "No limit"),
    ];

    /// As Soloist takes it, where 0 is no limit.
    pub fn megabytes(self) -> u32 {
        match self {
            Self::Gigabyte1 => 1_000,
            Self::Gigabytes2 => 2_000,
            Self::Gigabytes5 => 5_000,
            Self::Gigabytes10 => 10_000,
            Self::Unlimited => 0,
        }
    }
}
