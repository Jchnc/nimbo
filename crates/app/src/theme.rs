//! The active palette, translations and settings as a GPUI global, plus the
//! bridge to the component library's own theme.

use std::path::PathBuf;

use gpui_kit::component::{Theme as ComponentTheme, ThemeMode};
use gpui_kit::{App, AppContext as _, BoxShadow, Global, Hsla, point, px};
use nimbo_config::{
    AppMeta, Catalog, Config, FileTypeColors, I18n, Keymap, Palette, Rgba, ShadowLayer, ThemeKind,
    ViewMode,
};
use nimbo_core::FileType;
use nimbo_platform::{AppDirs, Os};

use crate::ui::metrics;

const USER_CONFIG_FILE: &str = "config.toml";

/// Converts a design token color into a GPUI color.
pub fn hsla(color: Rgba) -> Hsla {
    gpui_kit::Rgba {
        r: color.r,
        g: color.g,
        b: color.b,
        a: color.a,
    }
    .into()
}

/// The palette's tokens converted once into GPUI colors.
#[derive(Debug, Clone)]
pub struct Colors {
    pub bg: Hsla,
    pub panel: Hsla,
    pub muted: Hsla,
    pub hover: Hsla,
    pub border: Hsla,
    pub line: Hsla,
    pub text: Hsla,
    pub text2: Hsla,
    pub text3: Hsla,
    pub danger: Hsla,
    pub success: Hsla,
    pub overlay: Hsla,
    pub backdrop: Hsla,
    pub accent: Hsla,
    pub accent_text: Hsla,
    pub on_accent: Hsla,
    pub accent_soft: Hsla,
    pub accent_border: Hsla,
    pub inv: Hsla,
    pub on_inv: Hsla,
    pub inv_hover: Hsla,
    pub close_hover_bg: Hsla,
    pub close_hover_fg: Hsla,
    pub file_types: FileTypePalette,
    pub shadow: Vec<BoxShadow>,
}

/// Background and glyph color of a file-type icon.
#[derive(Debug, Clone, Copy)]
pub struct FileTypeTint {
    pub bg: Hsla,
    pub fg: Hsla,
}

impl FileTypeTint {
    fn new(colors: FileTypeColors) -> Self {
        Self {
            bg: hsla(colors.bg),
            fg: hsla(colors.fg),
        }
    }
}

/// Icon tints per file type. Folders use the accent instead, and plain text
/// and unrecognized files the neutral pair.
#[derive(Debug, Clone)]
pub struct FileTypePalette {
    archive: FileTypeTint,
    video: FileTypeTint,
    audio: FileTypeTint,
    image: FileTypeTint,
    document: FileTypeTint,
    pdf: FileTypeTint,
    sheet: FileTypeTint,
    slides: FileTypeTint,
    code: FileTypeTint,
    exec: FileTypeTint,
    font: FileTypeTint,
    design: FileTypeTint,
    neutral: FileTypeTint,
}

impl FileTypePalette {
    fn from_palette(palette: &Palette) -> Self {
        let types = &palette.file_types;
        Self {
            archive: FileTypeTint::new(types.archive),
            video: FileTypeTint::new(types.video),
            audio: FileTypeTint::new(types.audio),
            image: FileTypeTint::new(types.image),
            document: FileTypeTint::new(types.doc),
            pdf: FileTypeTint::new(types.pdf),
            sheet: FileTypeTint::new(types.sheet),
            slides: FileTypeTint::new(types.slides),
            code: FileTypeTint::new(types.code),
            exec: FileTypeTint::new(types.exec),
            font: FileTypeTint::new(types.font),
            design: FileTypeTint::new(types.design),
            neutral: FileTypeTint {
                bg: hsla(palette.colors.muted),
                fg: hsla(palette.colors.text2),
            },
        }
    }

    /// The tint of the icon of a `file_type` file.
    pub fn of(&self, file_type: FileType) -> FileTypeTint {
        match file_type {
            FileType::Archive => self.archive,
            FileType::Video => self.video,
            FileType::Audio => self.audio,
            FileType::Image => self.image,
            FileType::Document => self.document,
            FileType::Pdf => self.pdf,
            FileType::Spreadsheet => self.sheet,
            FileType::Presentation => self.slides,
            FileType::Code => self.code,
            FileType::Executable => self.exec,
            FileType::Font => self.font,
            FileType::Design | FileType::Model3d => self.design,
            FileType::Folder | FileType::Text | FileType::Generic => self.neutral,
        }
    }
}

impl Colors {
    fn from_palette(palette: &Palette) -> Self {
        let c = &palette.colors;
        Self {
            bg: hsla(c.bg),
            panel: hsla(c.panel),
            muted: hsla(c.muted),
            hover: hsla(c.hover),
            border: hsla(c.border),
            line: hsla(c.line),
            text: hsla(c.text),
            text2: hsla(c.text2),
            text3: hsla(c.text3),
            danger: hsla(c.danger),
            success: hsla(c.success),
            overlay: hsla(c.overlay),
            backdrop: hsla(c.backdrop),
            accent: hsla(palette.accent),
            accent_text: hsla(palette.accent_text),
            on_accent: hsla(palette.on_accent),
            accent_soft: hsla(palette.accent_soft),
            accent_border: hsla(palette.accent_border),
            inv: hsla(c.inv),
            on_inv: hsla(c.on_inv),
            inv_hover: hsla(c.inv_hover),
            close_hover_bg: hsla(palette.window.close_hover_bg),
            close_hover_fg: hsla(palette.window.close_hover_fg),
            file_types: FileTypePalette::from_palette(palette),
            shadow: palette.shadow.iter().map(box_shadow).collect(),
        }
    }
}

fn box_shadow(layer: &ShadowLayer) -> BoxShadow {
    BoxShadow {
        color: hsla(layer.color),
        offset: point(px(layer.x), px(layer.y)),
        blur_radius: px(layer.blur),
        spread_radius: px(layer.spread),
        inset: false,
    }
}

/// Everything views read but do not own: identity, settings, active palette,
/// translations and key bindings. Registered once as a GPUI global.
#[derive(Debug)]
pub struct Env {
    pub meta: AppMeta,
    pub dirs: AppDirs,
    pub config: Config,
    pub catalog: Catalog,
    pub i18n: I18n,
    pub keymap: Keymap,
    pub os: Os,
    palette: Palette,
    colors: Colors,
}

impl Global for Env {}

impl Env {
    /// Builds the environment, resolving the palette selected in `config`.
    pub fn new(
        meta: AppMeta,
        dirs: AppDirs,
        config: Config,
        catalog: Catalog,
        i18n: I18n,
        keymap: Keymap,
    ) -> anyhow::Result<Self> {
        #[cfg(debug_assertions)]
        let config = crate::dev_fixture::themed(config);
        let palette = catalog.palette(&config.appearance.theme, &config.appearance.accent)?;
        Ok(Self {
            colors: Colors::from_palette(&palette),
            palette,
            meta,
            dirs,
            config,
            catalog,
            i18n,
            keymap,
            os: Os::current(),
        })
    }

    /// The active palette.
    pub fn palette(&self) -> &Palette {
        &self.palette
    }

    /// The active palette as GPUI colors.
    pub fn colors(&self) -> &Colors {
        &self.colors
    }

    /// Translates `key`.
    pub fn t(&self, key: &str) -> String {
        self.i18n.t(key).to_owned()
    }

    /// Translates `key`, filling `{name}` placeholders.
    pub fn t_with(&self, key: &str, args: &[(&str, &str)]) -> String {
        self.i18n.t_with(key, args)
    }

    fn user_config_path(&self) -> PathBuf {
        self.dirs.config_dir().join(USER_CONFIG_FILE)
    }
}

/// Access to the [`Env`] global from any GPUI context.
pub trait EnvExt {
    fn env(&self) -> &Env;
}

impl EnvExt for App {
    fn env(&self) -> &Env {
        self.global::<Env>()
    }
}

/// Switches theme and accent: updates the global, restyles the component
/// library, repaints every window and persists the choice off the UI thread.
pub fn apply_appearance(theme_id: &str, accent_id: &str, cx: &mut App) {
    let palette = match cx.env().catalog.palette(theme_id, accent_id) {
        Ok(palette) => palette,
        Err(error) => {
            tracing::warn!(%error, theme_id, accent_id, "ignoring unknown appearance");
            return;
        }
    };
    let env = cx.global_mut::<Env>();
    env.colors = Colors::from_palette(&palette);
    env.palette = palette;
    env.config.appearance.theme = theme_id.to_owned();
    env.config.appearance.accent = accent_id.to_owned();
    sync_component_theme(cx);
    cx.refresh_windows();

    let path = cx.env().user_config_path();
    let (theme, accent) = (theme_id.to_owned(), accent_id.to_owned());
    cx.background_spawn(async move {
        if let Err(error) = nimbo_config::save_appearance(&path, &theme, &accent) {
            tracing::error!(%error, "could not save the appearance");
        }
    })
    .detach();
}

/// Remembers `mode` as the way the file list is drawn: updates the settings
/// in memory and saves them off the UI thread.
pub fn save_view_mode(mode: ViewMode, cx: &mut App) {
    cx.global_mut::<Env>().config.layout.view_mode = mode;
    let path = cx.env().user_config_path();
    cx.background_spawn(async move {
        if let Err(error) = nimbo_config::save_view_mode(&path, mode) {
            tracing::error!(%error, "could not save the view mode");
        }
    })
    .detach();
}

/// Makes the component library (used for the text input) follow the palette.
pub fn sync_component_theme(cx: &mut App) {
    let env = cx.env();
    let mode = match env.palette.kind {
        ThemeKind::Dark => ThemeMode::Dark,
        ThemeKind::Light => ThemeMode::Light,
    };
    let c = env.palette.colors.clone();
    let (accent, on_accent) = (env.palette.accent, env.palette.on_accent);
    let selection = env.palette.accent_soft;
    ComponentTheme::change(mode, None, cx);
    ComponentTheme::update(cx, |theme| {
        theme.font_family = metrics::FONT_UI.into();
        theme.mono_font_family = metrics::FONT_MONO.into();
        theme.font_size = metrics::FONT_SIZE_BASE;
        theme.colors.background = hsla(c.panel);
        theme.colors.foreground = hsla(c.text);
        theme.colors.border = hsla(c.border);
        theme.colors.input = hsla(c.border);
        theme.colors.caret = hsla(c.text);
        theme.colors.selection = hsla(selection);
        theme.colors.muted = hsla(c.muted);
        theme.colors.muted_foreground = hsla(c.text3);
        theme.colors.popover = hsla(c.panel);
        theme.colors.popover_foreground = hsla(c.text);
        theme.colors.ring = hsla(accent);
        theme.colors.primary = hsla(accent);
        theme.colors.primary_foreground = hsla(on_accent);
        theme.colors.danger = hsla(c.danger);
        theme.colors.success = hsla(c.success);
        theme.colors.scrollbar = gpui_kit::transparent_black();
        theme.colors.scrollbar_thumb = hsla(c.scrollbar_thumb);
        theme.colors.scrollbar_thumb_hover = hsla(c.scrollbar_thumb_hover);
    });
}
