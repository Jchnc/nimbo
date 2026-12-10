//! Account photos: downloaded once per URL with the app's HTTP client, kept
//! in memory and handed to GPUI as decoded-on-demand images.

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::{App, Global, Image, ImageFormat};

use crate::services::Services;

/// Photos larger than this are not worth keeping in memory.
const MAX_PHOTO_BYTES: usize = 4 << 20;

enum Slot {
    Loading,
    Ready(Arc<Image>),
    Failed,
}

#[derive(Default)]
struct Cache(HashMap<String, Slot>);

impl Global for Cache {}

/// The photo at `url` once it is available. The first call starts the
/// download; windows refresh when it finishes. `None` while loading or when
/// the download failed.
pub fn photo(url: &str, cx: &mut App) -> Option<Arc<Image>> {
    match cx.default_global::<Cache>().0.get(url) {
        Some(Slot::Ready(image)) => return Some(image.clone()),
        Some(Slot::Loading | Slot::Failed) => return None,
        None => {}
    }
    cx.default_global::<Cache>()
        .0
        .insert(url.to_owned(), Slot::Loading);
    let services = cx.global::<Services>();
    let http = services.http().clone();
    let target = url.to_owned();
    let download = services.spawn(async move { fetch(&http, &target).await });
    let key = url.to_owned();
    cx.spawn(async move |cx| {
        let slot = match download.await {
            Ok(Some(image)) => Slot::Ready(Arc::new(image)),
            _ => Slot::Failed,
        };
        cx.update(|cx| {
            cx.default_global::<Cache>().0.insert(key, slot);
            cx.refresh_windows();
        });
    })
    .detach();
    None
}

async fn fetch(http: &reqwest::Client, url: &str) -> Option<Image> {
    let result = async {
        let bytes = http
            .get(url)
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await?;
        Ok::<_, reqwest::Error>(bytes)
    }
    .await;
    let bytes = match result {
        Ok(bytes) => bytes,
        Err(error) => {
            tracing::warn!(%error, "could not download an account photo");
            return None;
        }
    };
    if bytes.len() > MAX_PHOTO_BYTES {
        tracing::warn!(size = bytes.len(), "account photo is too large");
        return None;
    }
    let format = sniff(&bytes)?;
    Some(Image::from_bytes(format, bytes.to_vec()))
}

/// The image format from the file signature.
fn sniff(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some(ImageFormat::Png)
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(ImageFormat::Jpeg)
    } else if bytes.starts_with(b"GIF8") {
        Some(ImageFormat::Gif)
    } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(ImageFormat::Webp)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{ImageFormat, sniff};

    #[test]
    fn recognizes_common_formats() {
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0xE0]), Some(ImageFormat::Jpeg));
        assert_eq!(sniff(b"\x89PNG\r\n"), Some(ImageFormat::Png));
        assert_eq!(sniff(b"RIFF\0\0\0\0WEBPVP8 "), Some(ImageFormat::Webp));
        assert_eq!(sniff(b"<html>"), None);
    }
}
