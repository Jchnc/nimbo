use crate::{Error, Result};

/// Opens `url` in the default browser.
///
/// Only `http` and `https` URLs are accepted, so remote data can never make
/// the app launch arbitrary local handlers.
pub fn open_url(url: &str) -> Result<()> {
    if !is_web_url(url) {
        return Err(Error::UnsupportedUrl(url.to_owned()));
    }
    open::that(url).map_err(Error::OpenUrl)
}

fn is_web_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_web_urls() {
        assert!(is_web_url("https://drive.google.com/file/d/1"));
        assert!(is_web_url("HTTP://example.com"));
        assert!(!is_web_url("file:///C:/Windows/System32/calc.exe"));
        assert!(!is_web_url("calc.exe"));
    }

    #[test]
    fn open_url_rejects_other_schemes() {
        assert!(matches!(
            open_url("javascript:alert(1)"),
            Err(Error::UnsupportedUrl(_))
        ));
    }
}
