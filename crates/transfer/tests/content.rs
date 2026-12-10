#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use nimbo_core::FileId;
use nimbo_transfer::{ContentSource, ContentStream};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, Request, Respond, ResponseTemplate};

/// Serves `data` for `alt=media`, honouring open-ended ranges (`bytes=N-`).
struct Media(Vec<u8>);

impl Respond for Media {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let Some(range) = request.headers.get("range") else {
            return ResponseTemplate::new(200).set_body_bytes(self.0.clone());
        };
        let range = range.to_str().unwrap();
        let start: usize = range["bytes=".len()..]
            .trim_end_matches('-')
            .parse()
            .unwrap();
        if start >= self.0.len() {
            return ResponseTemplate::new(416);
        }
        let len = self.0.len();
        ResponseTemplate::new(206)
            .insert_header(
                "Content-Range",
                format!("bytes {start}-{}/{len}", len - 1).as_str(),
            )
            .set_body_bytes(self.0[start..].to_vec())
    }
}

async fn read_all(stream: &mut ContentStream, buffer: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut chunk = vec![0; buffer];
    loop {
        let read = stream.read(&mut chunk).await.unwrap();
        if read == 0 {
            return out;
        }
        out.extend_from_slice(&chunk[..read]);
    }
}

async fn mount(h: &Harness, data: &[u8]) {
    Mock::given(method("GET"))
        .and(path("/drive/v3/files/f"))
        .and(query_param("alt", "media"))
        .respond_with(Media(data.to_vec()))
        .mount(&h.server)
        .await;
}

#[tokio::test]
async fn streams_a_file_through_small_buffers() {
    let h = harness().await;
    let data = sample(3 * CHUNK + 17);
    mount(&h, &data).await;

    let mut stream = h
        .manager
        .content_source()
        .open(&FileId::new("f"), 0)
        .await
        .unwrap();

    assert_eq!(read_all(&mut stream, 10 * KIB).await, data);
    assert_eq!(stream.position(), data.len() as u64);
}

#[tokio::test]
async fn opening_at_an_offset_continues_from_there() {
    let h = harness().await;
    let data = sample(5000);
    mount(&h, &data).await;

    let mut stream = h
        .manager
        .content_source()
        .open(&FileId::new("f"), 1234)
        .await
        .unwrap();

    assert_eq!(read_all(&mut stream, 700).await, data[1234..]);
}

#[tokio::test]
async fn opening_past_the_end_reads_nothing() {
    let h = harness().await;
    let data = sample(100);
    mount(&h, &data).await;

    let mut stream = h
        .manager
        .content_source()
        .open(&FileId::new("f"), 100)
        .await
        .unwrap();

    assert!(read_all(&mut stream, 64).await.is_empty());
}

#[tokio::test]
async fn native_documents_are_exported_in_the_configured_format() {
    let h = harness().await;
    let exported = b"PK exported bytes".to_vec();
    Mock::given(method("GET"))
        .and(path("/drive/v3/files/doc/export"))
        .and(query_param(
            "mimeType",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        ))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(exported.clone()))
        .mount(&h.server)
        .await;
    let source = h.manager.content_source();
    let mime = "application/vnd.google-apps.document";

    assert!(ContentSource::is_exported(mime));
    assert_eq!(source.file_name("Plan", mime).unwrap(), "Plan.docx");
    assert_eq!(
        source.export(&FileId::new("doc"), mime).await.unwrap(),
        exported
    );
}

#[tokio::test]
async fn regular_files_keep_their_names() {
    let h = harness().await;
    let source = h.manager.content_source();
    assert!(!ContentSource::is_exported("image/png"));
    assert_eq!(source.file_name("a:b.png", "image/png").unwrap(), "a_b.png");
}
