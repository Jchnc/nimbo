use crate::accent::{Accent, Derived};
use crate::color::Rgba;
use crate::theme::{
    FileTypePalette, ShadowLayer, Theme, ThemeColors, ThemeKind, ThemePreview, WindowColors,
};

/// A theme combined with an accent: the final token set the UI reads.
#[derive(Debug, Clone, PartialEq)]
pub struct Palette {
    pub theme_id: String,
    pub accent_id: String,
    pub kind: ThemeKind,
    pub colors: ThemeColors,
    pub file_types: FileTypePalette,
    pub window: WindowColors,
    pub preview: ThemePreview,
    pub shadow: Vec<ShadowLayer>,
    pub accent: Rgba,
    pub accent_text: Rgba,
    /// Text drawn on top of `accent`.
    pub on_accent: Rgba,
    /// Translucent accent for selections and folder fills.
    pub accent_soft: Rgba,
    /// Translucent accent for outlines of highlighted targets.
    pub accent_border: Rgba,
}

impl Palette {
    /// Resolves `accent` against `theme`, applying the derivation rules for its kind.
    pub fn resolve(theme: &Theme, accent: &Accent, derived: &Derived) -> Self {
        let colors = accent.colors(theme.kind);
        let rules = derived.for_kind(theme.kind);
        Self {
            theme_id: theme.id.clone(),
            accent_id: accent.id.clone(),
            kind: theme.kind,
            colors: theme.colors.clone(),
            file_types: theme.file_types.clone(),
            window: theme.window,
            preview: theme.preview,
            shadow: theme.shadow.clone(),
            accent: colors.accent,
            accent_text: colors.accent_text,
            on_accent: rules.on_accent,
            accent_soft: colors.accent.with_alpha(rules.soft_alpha),
            accent_border: colors.accent.with_alpha(rules.border_alpha),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;

    /// Minimum contrast for readable text (WCAG AA, normal size).
    const MIN_TEXT_CONTRAST: f32 = 4.5;

    fn labelled_pairs(p: &Palette) -> Vec<(String, Rgba, Rgba)> {
        let c = &p.colors;
        let mut pairs = Vec::new();
        let mut add = |label: &str, fg: Rgba, bg: Rgba| pairs.push((label.to_owned(), fg, bg));

        for (text_name, text) in [("text", c.text), ("text2", c.text2)] {
            for (bg_name, bg) in [
                ("bg", c.bg),
                ("panel", c.panel),
                ("muted", c.muted),
                ("hover", c.hover),
            ] {
                add(&format!("{text_name} on {bg_name}"), text, bg);
            }
        }
        let soft_on_panel = p.accent_soft.over(c.panel);
        add("accent_text on panel", p.accent_text, c.panel);
        add("accent_text on bg", p.accent_text, c.bg);
        add(
            "accent_text on accent_soft/panel",
            p.accent_text,
            soft_on_panel,
        );
        add("on_accent on accent", p.on_accent, p.accent);
        add("on_inv on inv", c.on_inv, c.inv);
        add("on_inv on inv_hover", c.on_inv, c.inv_hover);
        add("success on panel", c.success, c.panel);
        add("danger on panel", c.danger, c.panel);
        add(
            "close_hover_fg on close_hover_bg",
            p.window.close_hover_fg,
            p.window.close_hover_bg,
        );
        // text3 is intentionally absent: it is decorative and exempt from AA.
        for (name, ft) in p.file_types.entries() {
            add(&format!("ft_{name}_fg on ft_{name}_bg"), ft.fg, ft.bg);
        }
        pairs
    }

    #[test]
    fn every_readable_pair_meets_wcag_aa() {
        let catalog = Catalog::embedded().unwrap();
        let mut lowest: Option<(f32, String)> = None;
        let mut failures = Vec::new();

        for theme in catalog.themes().iter() {
            for accent in catalog.accents().iter() {
                let palette = catalog.palette(&theme.id, &accent.id).unwrap();
                for (label, fg, bg) in labelled_pairs(&palette) {
                    let ratio = fg.contrast_ratio(bg);
                    let context = format!("{label} [{} / {}]", theme.id, accent.id);
                    if ratio < MIN_TEXT_CONTRAST {
                        failures.push(format!("{context}: {ratio:.2}"));
                    }
                    if lowest.as_ref().is_none_or(|(min, _)| ratio < *min) {
                        lowest = Some((ratio, context));
                    }
                }
            }
        }

        if let Some((ratio, context)) = &lowest {
            println!("minimum contrast: {ratio:.2}:1 ({context})");
        }
        assert!(
            failures.is_empty(),
            "pairs below {MIN_TEXT_CONTRAST}:1:\n{}",
            failures.join("\n")
        );
    }

    /// The storage bar draws these on the `hover` track; graphics need 3:1.
    #[test]
    fn storage_bar_colors_stand_out_from_their_track() {
        let catalog = Catalog::embedded().unwrap();
        let mut failures = Vec::new();
        for theme in catalog.themes().iter() {
            let palette = catalog.palette(&theme.id, "celeste").unwrap();
            let types = &palette.file_types;
            for (name, color) in [
                ("video", types.video.fg),
                ("image", types.image.fg),
                ("audio", types.audio.fg),
                ("doc", types.doc.fg),
                ("archive", types.archive.fg),
                ("other (text2)", palette.colors.text2),
            ] {
                let ratio = color.contrast_ratio(palette.colors.hover);
                if ratio < 3.0 {
                    failures.push(format!("{name} on hover [{}]: {ratio:.2}", theme.id));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn derived_colors_use_theme_kind_rules() {
        let catalog = Catalog::embedded().unwrap();
        let dark = catalog.palette("oscuro", "celeste").unwrap();
        let light = catalog.palette("claro", "celeste").unwrap();
        assert_eq!(dark.accent_soft.a, 0.15);
        assert_eq!(light.accent_soft.a, 0.10);
        assert_eq!(dark.accent.to_string(), "#60a5fa");
        assert_eq!(light.accent.to_string(), "#2563eb");
        assert_eq!(dark.accent_border.a, 0.40);
        assert_eq!(light.accent_border.a, 0.35);
    }
}
