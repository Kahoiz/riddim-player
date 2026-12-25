//! The words of a song, and when they are sung.

use std::time::Duration;

use anyhow::{Context, Result};
use serde::Deserialize;

/// How Spotify calls lyrics that tell when each line starts.
const TIMED: [&str; 2] = ["LINE_SYNCED", "SYLLABLE_SYNCED"];
/// Where nobody sings.
const PAUSE: &str = "♪";

#[derive(Clone, Debug, PartialEq)]
pub struct Lyrics {
    /// In the order they are sung.
    pub lines: Vec<Line>,
    pub is_timed: bool,
    /// Who wrote them down.
    pub provider: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub start: Duration,
    pub words: String,
}

impl Lyrics {
    /// None if there are no lines in the answer.
    pub fn read(answer: &[u8]) -> Result<Option<Self>> {
        let answer: Answer = serde_json::from_slice(answer).context("reading the lyrics")?;
        let found = answer.lyrics;
        let mut lines = found
            .lines
            .into_iter()
            .map(Line::try_from)
            .collect::<Result<Vec<_>>>()?;
        if lines.iter().all(|line| line.words == PAUSE) {
            return Ok(None);
        }
        let is_timed = TIMED.contains(&found.sync_type.as_str());
        if is_timed {
            lines.sort_by_key(|line| line.start);
        }
        Ok(Some(Self {
            lines,
            is_timed,
            provider: found.provider,
        }))
    }

    /// None before the first line, and without times.
    pub fn line_at(&self, position: Duration) -> Option<usize> {
        if !self.is_timed {
            return None;
        }
        let started = self.lines.partition_point(|line| line.start <= position);
        started.checked_sub(1)
    }

    pub fn next_start(&self, position: Duration) -> Option<Duration> {
        let next = self.line_at(position).map_or(0, |index| index + 1);
        let line = self.lines.get(next).filter(|_| self.is_timed)?;
        Some(line.start)
    }
}

#[derive(Deserialize)]
struct Answer {
    lyrics: Found,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Found {
    #[serde(default)]
    sync_type: String,
    #[serde(default)]
    lines: Vec<FoundLine>,
    #[serde(default, rename = "providerDisplayName")]
    provider: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FoundLine {
    start_time_ms: String,
    words: String,
}

impl TryFrom<FoundLine> for Line {
    type Error = anyhow::Error;

    fn try_from(line: FoundLine) -> Result<Self> {
        let start = &line.start_time_ms;
        let start = start
            .parse()
            .with_context(|| format!("a line starts at {start:?}"))?;
        let words = line.words.trim();
        Ok(Self {
            start: Duration::from_millis(start),
            words: if words.is_empty() { PAUSE } else { words }.to_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn read(sync_type: &str, lines: &[(&str, &str)]) -> Result<Option<Lyrics>> {
        let lines: Vec<Value> = lines
            .iter()
            .map(|(start, words)| json!({ "startTimeMs": start, "words": words, "syllables": [] }))
            .collect();
        let answer = json!({
            "lyrics": {
                "syncType": sync_type,
                "lines": lines,
                "providerDisplayName": "Musixmatch",
            },
            "colors": { "text": -1 },
        });
        Lyrics::read(answer.to_string().as_bytes())
    }

    #[test]
    fn a_line_is_sung_until_the_next_one_starts() {
        let lines = [("3000", " Blå måne "), ("1000", "Hello"), ("5000", "")];
        let lyrics = read("LINE_SYNCED", &lines).unwrap().unwrap();
        let words: Vec<_> = lyrics.lines.iter().map(|line| &line.words).collect();
        assert_eq!(words, ["Hello", "Blå måne", "♪"]);
        assert_eq!(lyrics.provider, "Musixmatch");
        for (at, line, next) in [
            (0, None, Some(1000)),
            (999, None, Some(1000)),
            (1000, Some(0), Some(3000)),
            (2999, Some(0), Some(3000)),
            (3000, Some(1), Some(5000)),
            (600_000, Some(2), None),
        ] {
            let at = Duration::from_millis(at);
            assert_eq!(lyrics.line_at(at), line, "{at:?}");
            assert_eq!(lyrics.next_start(at), next.map(Duration::from_millis));
        }
    }

    #[test]
    fn lyrics_without_times_keep_their_order() {
        let lyrics = read("UNSYNCED", &[("0", "one"), ("0", "two")]);
        let lyrics = lyrics.unwrap().unwrap();
        assert!(!lyrics.is_timed);
        assert_eq!(lyrics.lines[1].words, "two");
        assert_eq!(lyrics.line_at(Duration::from_secs(9)), None);
        assert_eq!(lyrics.next_start(Duration::ZERO), None);
    }

    #[test]
    fn nothing_but_pauses_is_no_lyrics_and_nonsense_is_a_mistake() {
        for lines in [&[][..], &[("0", "")], &[("0", "♪"), ("9", " ")]] {
            assert_eq!(read("LINE_SYNCED", lines).unwrap(), None);
        }
        for start in ["", "soon", "-1", "1.5", "99999999999999999999"] {
            assert!(read("LINE_SYNCED", &[(start, "x")]).is_err(), "{start:?}");
        }
        for answer in [
            "",
            "{}",
            "[]",
            r#"{"lyrics":null}"#,
            r#"{"lyrics":{"lines":7}}"#,
        ] {
            assert!(Lyrics::read(answer.as_bytes()).is_err(), "{answer}");
        }
    }
}
