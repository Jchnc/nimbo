use gpui_kit::prelude::*;
use gpui_kit::{App, FontWeight, Pixels, SharedString, Window, div, img};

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
        self.photo = url.map(|url| SharedString::from(url.to_owned()));
        self
    }

    /// The compact 20px variant used in the account menu.
    pub fn small(mut self) -> Self {
        self.size = metrics::AVATAR_SIZE_SMALL;
        self.font_size = metrics::AVATAR_FONT_SIZE_SMALL;
        self
    }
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
            .bg(colors.accent_soft)
            .map(|avatar| match photo {
                Some(image) => avatar.child(
                    img(image)
                        .size_full()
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
    use super::initials;

    #[test]
    fn takes_the_first_two_words() {
        assert_eq!(initials("Jhon D."), "JD");
        assert_eq!(initials("ana maria lopez"), "AM");
        assert_eq!(initials("Plata"), "P");
        assert_eq!(initials(""), "");
    }
}
