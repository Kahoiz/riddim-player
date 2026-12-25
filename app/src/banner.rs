//! The wide picture on an artist's page. Spotify's web player gets it with a
//! query that Spotify has stored, so it may stop working one day.

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::search::covers_at;

const STORED_QUERY: &str = "eafb1620d783ece118e72fbfede2b0064483e029d3c1aafafa1c2de0e25a89e7";

pub fn request(artist: &str) -> Value {
    json!({
        "operationName": "queryArtistOverview",
        "variables": {
            "uri": artist,
            "locale": "",
            "preReleaseV2": false,
            "includeMusicVideoPreviews": false,
        },
        "extensions": {
            "persistedQuery": { "version": 1, "sha256Hash": STORED_QUERY },
        },
    })
}

/// The id of the largest one. Not every artist has any.
pub fn read(answer: &[u8]) -> Result<Option<String>> {
    let answer: Answer = serde_json::from_slice(answer).context("reading about the artist")?;
    let artist = answer
        .data
        .and_then(|data| data.artist)
        .context("Spotify did not tell about the artist")?;
    let sources = artist
        .header
        .and_then(|header| header.data)
        .map_or_else(Vec::new, |picture| picture.sources);
    let largest = sources.iter().max_by_key(|source| source.width);
    Ok(largest.and_then(|source| covers_at(&source.url).into_iter().next()))
}

#[derive(Deserialize)]
struct Answer {
    data: Option<Data>,
}

#[derive(Deserialize)]
struct Data {
    #[serde(rename = "artistUnion")]
    artist: Option<FoundArtist>,
}

#[derive(Deserialize)]
struct FoundArtist {
    #[serde(rename = "headerImage")]
    header: Option<Header>,
}

#[derive(Deserialize)]
struct Header {
    data: Option<Picture>,
}

#[derive(Deserialize)]
struct Picture {
    #[serde(default)]
    sources: Vec<Source>,
}

#[derive(Deserialize)]
struct Source {
    url: String,
    #[serde(alias = "maxWidth")]
    width: Option<u32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "ab6761860000101687a29c90de3b2398c29c34f0";

    fn read_header(header: Value) -> Option<String> {
        let answer = json!({ "data": { "artistUnion": { "headerImage": header } } });
        read(answer.to_string().as_bytes()).unwrap()
    }

    #[test]
    fn the_largest_picture_is_the_banner() {
        let source = |id: &str, width: Value| {
            let url = format!("https://image-cdn.example/image/{id}");
            json!({ "url": url, "maxWidth": width })
        };
        let small = "0".repeat(40);
        let sources = json!([source(&small, json!(640)), source(ID, json!(2660))]);
        let header = json!({ "data": { "__typename": "ImageV2", "sources": sources } });
        assert_eq!(read_header(header).as_deref(), Some(ID));

        let unsized_one = json!({ "data": { "sources": [source(ID, Value::Null)] } });
        assert_eq!(read_header(unsized_one).as_deref(), Some(ID));
    }

    #[test]
    fn an_artist_may_have_no_banner_but_an_odd_answer_is_a_mistake() {
        for header in [
            Value::Null,
            json!({ "data": null }),
            json!({ "data": {} }),
            json!({ "data": { "sources": [] } }),
        ] {
            assert_eq!(read_header(header), None);
        }
        for answer in [
            "",
            "{}",
            r#"{"data":null}"#,
            r#"{"data":{"artistUnion":null}}"#,
        ] {
            assert!(read(answer.as_bytes()).is_err(), "{answer}");
        }
    }
}
