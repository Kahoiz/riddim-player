//! Library and search reads over the librespot session, without the Web API.

use anyhow::{Context, Result};
use http::{
    HeaderMap, HeaderValue, Method,
    header::{ACCEPT, CONTENT_TYPE},
};
use librespot_core::Session;
use prost::Message;

const COLLECTION_CONTENT_TYPE: &str = "application/vnd.collection-v2.spotify.proto";
const PAGE_SIZE: i32 = 300;

// librespot 0.8 ships collection2v2.proto but does not compile it.
#[derive(Clone, PartialEq, Message)]
struct PageRequest {
    #[prost(string, tag = "1")]
    username: String,
    #[prost(string, tag = "2")]
    set: String,
    #[prost(string, tag = "3")]
    pagination_token: String,
    #[prost(int32, tag = "4")]
    limit: i32,
}

#[derive(Clone, PartialEq, Message)]
struct CollectionItem {
    #[prost(string, tag = "1")]
    uri: String,
}

#[derive(Clone, PartialEq, Message)]
struct PageResponse {
    #[prost(message, repeated, tag = "1")]
    items: Vec<CollectionItem>,
    #[prost(string, tag = "2")]
    next_page_token: String,
}

/// URIs of every liked song and saved album.
pub async fn saved_uris(session: &Session) -> Result<Vec<String>> {
    let mut uris = Vec::new();
    let mut pagination_token = String::new();

    loop {
        let request = PageRequest {
            username: session.username(),
            set: "collection".into(),
            pagination_token,
            limit: PAGE_SIZE,
        };
        let body = session
            .spclient()
            .request(
                &Method::POST,
                "/collection/v2/paging",
                Some(collection_headers()),
                Some(&request.encode_to_vec()),
            )
            .await
            .context("reading the saved collection")?;
        let page = PageResponse::decode(body).context("decoding the saved collection")?;

        uris.extend(page.items.into_iter().map(|item| item.uri));
        if page.next_page_token.is_empty() {
            return Ok(uris);
        }
        pagination_token = page.next_page_token;
    }
}

/// Size in bytes of the account's playlist list.
pub async fn playlist_list_bytes(session: &Session) -> Result<usize> {
    let body = session
        .spclient()
        .get_rootlist(0, None)
        .await
        .context("reading the playlist list")?;
    Ok(body.len())
}

/// Track URIs Spotify's context resolver returns for a search.
pub async fn search_uris(session: &Session, query: &str) -> Result<Vec<String>> {
    let context = session
        .spclient()
        .get_context(&search_uri(query))
        .await
        .with_context(|| format!("searching for {query:?}"))?;
    Ok(context
        .pages
        .into_iter()
        .flat_map(|page| page.tracks)
        .filter_map(|track| track.uri)
        .collect())
}

fn search_uri(query: &str) -> String {
    let encoded: String = form_urlencoded::byte_serialize(query.as_bytes()).collect();
    format!("spotify:search:{encoded}")
}

fn collection_headers() -> HeaderMap {
    let content_type = HeaderValue::from_static(COLLECTION_CONTENT_TYPE);
    HeaderMap::from_iter([(CONTENT_TYPE, content_type.clone()), (ACCEPT, content_type)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_uri_escapes_everything_outside_the_query() {
        assert_eq!(search_uri("never gonna"), "spotify:search:never+gonna");
        assert_eq!(search_uri("a:b/c?d&e"), "spotify:search:a%3Ab%2Fc%3Fd%26e");
        assert_eq!(search_uri("blå 東"), "spotify:search:bl%C3%A5+%E6%9D%B1");
        assert_eq!(search_uri(""), "spotify:search:");
    }

    #[test]
    fn page_response_skips_fields_it_does_not_declare() {
        let uri = b"spotify:track:x";
        // Item: uri (field 1), then added_at (field 2) which CollectionItem omits.
        let mut item = vec![0x0a, uri.len() as u8];
        item.extend_from_slice(uri);
        item.extend_from_slice(&[0x10, 0x05]);
        let mut page = vec![0x0a, item.len() as u8];
        page.extend(item);
        page.extend_from_slice(&[0x12, 0x01, b'n']);

        let decoded = PageResponse::decode(page.as_slice()).unwrap();

        assert_eq!(decoded.items[0].uri, "spotify:track:x");
        assert_eq!(decoded.next_page_token, "n");
    }
}
