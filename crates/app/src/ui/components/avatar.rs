use gpui_kit::prelude::*;
use gpui_kit::{App, FontWeight, ObjectFit, Pixels, SharedString, Window, div, img};

use crate::avatars;
use crate::theme::EnvExt;
use crate::ui::metrics;

/// A circular account avatar: the Google photo when there is one, otherwise
/// the person's initials on the soft accent.
#[derive(IntoElement)]
pub struct Avatar {
    name: SharedString,
    photo: Option<SharedString>,
    size: Pixels,
    font_size: Pixels,
}

impl Avatar {
    pub fn new(name: impl Into<SharedString>) -> Self {
        Self {
            name: name.into(),
            photo: None,
            size: metrics::AVATAR_SIZE,
            font_size: metrics::AVATAR_FONT_SIZE,
        }
    }

    pub fn photo(mut self, url: Option<&str>) -> Self {
        self.photo = url.map(|url| SharedString::from(sharp_photo_url(url)));
        self
    }

    /// The variant of the lock screen.
    pub fn lock(mut self) -> Self {
        self.size = metrics::AVATAR_SIZE_LOCK;
        self.font_size = metrics::AVATAR_FONT_SIZE_LOCK;
        self
    }

    /// The small variant of the lock screen's account switcher.
    pub fn switcher(mut self) -> Self {
        self.size = metrics::AVATAR_SIZE_SWITCHER;
        self.font_size = metrics::AVATAR_FONT_SIZE_SWITCHER;
        self
    }

    /// The variant of the account menu rows.
    pub fn menu(mut self) -> Self {
        self.size = metrics::AVATAR_SIZE_MENU;
        self.font_size = metrics::AVATAR_FONT_SIZE_MENU;
        self
    }
}

/// Width Google photo URLs are asked for: about twice the largest avatar, so the
/// photo stays sharp on high-density screens.
const PHOTO_REQUEST_SIZE: u32 = 64;

/// Rewrites the size suffix of a Google photo URL (`...=s96-c`) to
/// [`PHOTO_REQUEST_SIZE`]; other URLs are returned as they are.
pub(crate) fn sharp_photo_url(url: &str) -> String {
    if let Some((base, size)) = url.rsplit_once("=s")
        && let Some((digits, crop)) = size.split_once('-')
        && !digits.is_empty()
        && digits.chars().all(|c| c.is_ascii_digit())
    {
        return format!("{base}=s{PHOTO_REQUEST_SIZE}-{crop}");
    }
    url.to_owned()
}

/// Up to two uppercase initials taken from the first two words of `name`.
pub(crate) fn initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|word| word.chars().next())
        .take(2)
        .flat_map(char::to_uppercase)
        .collect()
}

impl RenderOnce for Avatar {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let photo = self
            .photo
            .as_deref()
            .and_then(|url| avatars::photo(url, cx));
        let colors = cx.env().colors();
        let initials = initials(&self.name);
        let fallback = {
            let initials = initials.clone();
            let (fg, size) = (colors.accent_text, self.font_size);
            move || {
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(fg)
                    .text_size(size)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(initials.clone())
                    .into_any_element()
            }
        };
        div()
            .flex_none()
            .size(self.size)
            .rounded(metrics::RADIUS_FULL)
            .overflow_hidden()
            .bg(colors.accent_soft)
            .map(|avatar| match photo {
                Some(image) => avatar.child(
                    img(image)
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .rounded(metrics::RADIUS_FULL)
                        .with_fallback(fallback.clone())
                        .with_loading(fallback),
                ),
                None => avatar.child(fallback()),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{initials, sharp_photo_url};

    #[test]
    fn asks_google_for_a_sharp_photo() {
        assert_eq!(
            sharp_photo_url("https://lh3.googleusercontent.com/a/abc=s96-c"),
            "https://lh3.googleusercontent.com/a/abc=s64-c"
        );
        assert_eq!(
            sharp_photo_url("https://x.test/p.png"),
            "https://x.test/p.png"
        );
        assert_eq!(
            sharp_photo_url("https://x.test/a=sx-c"),
            "https://x.test/a=sx-c"
        );
    }

    #[test]
    fn takes_the_first_two_words() {
        assert_eq!(initials("Alex Morgan"), "AM");
        assert_eq!(initials("ana maria lopez"), "AM");
        assert_eq!(initials("Plata"), "P");
        assert_eq!(initials(""), "");
    }
}
