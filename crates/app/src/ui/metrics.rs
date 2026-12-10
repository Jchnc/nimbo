//! Design metrics from PLAN §4 and §5 as named constants. Panel widths that
//! the user can configure (sidebar, details) are not here; they come from
//! `config.layout`.

use gpui_kit::{Pixels, px};

// Window
pub const WINDOW_WIDTH: Pixels = px(1440.);
pub const WINDOW_HEIGHT: Pixels = px(900.);
pub const WINDOW_MIN_WIDTH: Pixels = px(1100.);
pub const WINDOW_MIN_HEIGHT: Pixels = px(720.);
/// Top-left of the native macOS traffic lights, centered in the logo row.
pub const TRAFFIC_LIGHTS_X: Pixels = px(16.);
pub const TRAFFIC_LIGHTS_Y: Pixels = px(21.);
/// Width the macOS traffic lights occupy, by which the logo shifts right.
pub const TRAFFIC_LIGHTS_WIDTH: Pixels = px(64.);
/// Thickness of the invisible resize border drawn with client decorations.
pub const RESIZE_BORDER: Pixels = px(5.);

// Typography
pub const FONT_UI: &str = "Geist";
pub const FONT_MONO: &str = "Geist Mono";
pub const FONT_SIZE_BASE: Pixels = px(13.);
pub const FONT_SIZE_SMALL: Pixels = px(12.);
pub const FONT_SIZE_CAPTION: Pixels = px(11.);
pub const FONT_SIZE_KBD: Pixels = px(10.5);
pub const FONT_SIZE_BADGE: Pixels = px(10.);
pub const FONT_SIZE_NAME: Pixels = px(14.);
pub const FONT_SIZE_TITLE: Pixels = px(15.);
pub const FONT_SIZE_HERO: Pixels = px(18.);
/// Line height as a multiple of the font size.
pub const LINE_HEIGHT: f32 = 1.25;

// Radii
pub const RADIUS_KBD: Pixels = px(4.);
pub const RADIUS_MENU_ITEM: Pixels = px(6.);
pub const RADIUS_CONTROL: Pixels = px(8.);
pub const RADIUS_BUTTON: Pixels = px(9.);
pub const RADIUS_MENU: Pixels = px(10.);
pub const RADIUS_EMPTY_ICON: Pixels = px(14.);
pub const RADIUS_PANEL: Pixels = px(12.);
pub const RADIUS_FULL: Pixels = px(999.);

// Icons
pub const ICON_STROKE: f32 = 1.8;
pub const ICON_STROKE_HEADER: f32 = 1.9;
pub const ICON_STROKE_CHEVRON: f32 = 2.;
pub const ICON_STROKE_UPLOAD: f32 = 2.1;
pub const ICON_STROKE_LOGO: f32 = 2.4;
pub const ICON_STROKE_CHECK: f32 = 2.2;
pub const ICON_STROKE_EMPTY: f32 = 1.7;
pub const ICON_STROKE_DETAILS_FOLDER: f32 = 1.1;
pub const ICON_SIZE: Pixels = px(16.);
pub const ICON_SIZE_SMALL: Pixels = px(15.);
pub const ICON_SIZE_CHECK: Pixels = px(13.);
pub const ICON_SIZE_WINDOW: Pixels = px(10.);
pub const ICON_SIZE_EMPTY: Pixels = px(24.);
/// The 24-unit folder glyph scaled like the mockup's 60x50 preview.
pub const ICON_SIZE_DETAILS_FOLDER: Pixels = px(54.5);

// Sidebar
pub const SIDEBAR_PADDING_X: Pixels = px(10.);
pub const SIDEBAR_PADDING_BOTTOM: Pixels = px(10.);
pub const HEADER_HEIGHT: Pixels = px(56.);
pub const LOGO_PADDING_X: Pixels = px(6.);
pub const LOGO_GAP: Pixels = px(10.);
pub const LOGO_SIZE: Pixels = px(26.);
pub const LOGO_RADIUS: Pixels = px(8.);
pub const LOGO_ICON_SIZE: Pixels = px(15.);
pub const ACTIONS_GAP: Pixels = px(6.);
pub const ACTIONS_MARGIN_BOTTOM: Pixels = px(14.);
pub const UPLOAD_BUTTON_HEIGHT: Pixels = px(36.);
pub const UPLOAD_BUTTON_GAP: Pixels = px(8.);
pub const NEW_FOLDER_BUTTON_SIZE: Pixels = px(36.);
pub const NAV_ITEM_HEIGHT: Pixels = px(32.);
pub const NAV_ITEM_PADDING_X: Pixels = px(10.);
pub const NAV_ITEM_GAP: Pixels = px(9.);
pub const NAV_LIST_GAP: Pixels = px(2.);
pub const NAV_INDENT_FIRST: Pixels = px(30.);
pub const NAV_INDENT_STEP: Pixels = px(20.);
pub const SECTION_TITLE_PADDING_TOP: Pixels = px(18.);
pub const SECTION_TITLE_PADDING_X: Pixels = px(10.);
pub const SECTION_TITLE_PADDING_BOTTOM: Pixels = px(6.);
pub const FOOTER_GAP: Pixels = px(10.);
pub const STORAGE_PADDING_X: Pixels = px(10.);
pub const STORAGE_GAP: Pixels = px(6.);
pub const STORAGE_BAR_HEIGHT: Pixels = px(4.);
pub const ACCOUNT_ROW_GAP: Pixels = px(10.);
pub const ACCOUNT_ROW_PADDING_TOP: Pixels = px(8.);
pub const ACCOUNT_ROW_PADDING_X: Pixels = px(6.);
pub const AVATAR_SIZE: Pixels = px(30.);
pub const AVATAR_SIZE_SMALL: Pixels = px(20.);
pub const AVATAR_FONT_SIZE: Pixels = px(12.);
pub const AVATAR_FONT_SIZE_SMALL: Pixels = px(9.);
/// Gap between the footer row and a popover opening upward from it.
pub const POPOVER_GAP: Pixels = px(7.);

// Header
pub const HEADER_GAP: Pixels = px(6.);
pub const ICON_BUTTON_SIZE: Pixels = px(32.);
pub const ICON_BUTTON_PADDING_X: Pixels = px(8.);
pub const BREADCRUMB_GAP: Pixels = px(4.);
pub const BREADCRUMB_MARGIN_LEFT: Pixels = px(6.);
pub const BREADCRUMB_PADDING_X: Pixels = px(6.);
pub const SEARCH_WIDTH: Pixels = px(260.);
pub const SEARCH_HEIGHT: Pixels = px(32.);
pub const SEARCH_GAP: Pixels = px(8.);
pub const SEARCH_PADDING_LEFT: Pixels = px(10.);
pub const SEARCH_PADDING_RIGHT: Pixels = px(8.);
pub const KBD_PADDING_X: Pixels = px(5.);
pub const KBD_PADDING_Y: Pixels = px(1.);
pub const DOT_SIZE: Pixels = px(7.);
pub const DOT_OFFSET: Pixels = px(6.);
pub const DOT_RING: Pixels = px(2.);
pub const COUNT_BADGE_SIZE: Pixels = px(16.);
pub const COUNT_BADGE_PADDING_X: Pixels = px(4.);
pub const COUNT_BADGE_TOP: Pixels = px(2.);
pub const COUNT_BADGE_RIGHT: Pixels = px(0.);
pub const WINDOW_CONTROLS_MARGIN_LEFT: Pixels = px(8.);
pub const WINDOW_CONTROL_WIDTH: Pixels = px(46.);
pub const WINDOW_CONTROL_HEIGHT: Pixels = px(44.);
pub const DISABLED_OPACITY: f32 = 0.4;

// Menus and popovers
pub const MENU_MIN_WIDTH: Pixels = px(210.);
pub const MENU_PADDING: Pixels = px(5.);
/// Distance between a header button and the menu it opens.
pub const MENU_OFFSET: Pixels = px(4.);
pub const MENU_ITEM_HEIGHT: Pixels = px(30.);
pub const MENU_ITEM_PADDING_X: Pixels = px(10.);
pub const MENU_ITEM_GAP: Pixels = px(8.);
pub const MENU_CHECK_WIDTH: Pixels = px(14.);
pub const MENU_TITLE_PADDING_TOP: Pixels = px(6.);
pub const MENU_TITLE_PADDING_X: Pixels = px(10.);
pub const MENU_TITLE_PADDING_BOTTOM: Pixels = px(4.);
pub const MENU_SEPARATOR_MARGIN_Y: Pixels = px(4.);
pub const ACCOUNT_ITEM_HEIGHT: Pixels = px(40.);

// Appearance popover
pub const APPEARANCE_WIDTH: Pixels = px(292.);
pub const APPEARANCE_PADDING: Pixels = px(14.);
pub const APPEARANCE_GAP: Pixels = px(14.);
pub const THEME_GRID_GAP: Pixels = px(10.);
pub const THEME_CARD_GAP: Pixels = px(6.);
pub const THEME_PREVIEW_HEIGHT: Pixels = px(46.);
pub const THEME_PREVIEW_SIDEBAR_SHARE: f32 = 0.3;
pub const THEME_PREVIEW_PANEL_MARGIN_TOP: Pixels = px(6.);
pub const THEME_PREVIEW_PANEL_PADDING: Pixels = px(7.);
pub const THEME_PREVIEW_PANEL_RADIUS: Pixels = px(5.);
pub const THEME_PREVIEW_LINE_GAP: Pixels = px(4.);
pub const THEME_PREVIEW_LINE_HEIGHT: Pixels = px(4.);
pub const THEME_PREVIEW_LINE_RADIUS: Pixels = px(2.);
pub const THEME_PREVIEW_LINE_LONG: f32 = 0.7;
pub const THEME_PREVIEW_LINE_SHORT: f32 = 0.45;
pub const RING_WIDTH: Pixels = px(1.);
pub const RING_WIDTH_SELECTED: Pixels = px(2.);
pub const ACCENT_SECTION_GAP: Pixels = px(8.);
pub const SWATCH_GAP: Pixels = px(9.);
pub const SWATCH_SIZE: Pixels = px(24.);
pub const SWATCH_BORDER: Pixels = px(2.);

// Content panel
pub const PANEL_MARGIN_RIGHT: Pixels = px(10.);
pub const PANEL_MARGIN_BOTTOM: Pixels = px(10.);
pub const TABLE_PADDING_X: Pixels = px(8.);
pub const TABLE_HEADER_HEIGHT: Pixels = px(36.);
pub const TABLE_CELL_PADDING_X: Pixels = px(12.);
pub const CHECKBOX_SIZE: Pixels = px(16.);
pub const COLUMN_CHECK: f32 = 0.05;
pub const COLUMN_NAME: f32 = 0.45;
pub const COLUMN_MODIFIED: f32 = 0.20;
pub const COLUMN_TYPE: f32 = 0.18;
pub const COLUMN_SIZE: f32 = 0.12;
pub const EMPTY_PADDING_Y: Pixels = px(72.);
pub const EMPTY_PADDING_X: Pixels = px(24.);
pub const EMPTY_GAP: Pixels = px(10.);
pub const EMPTY_ICON_BOX: Pixels = px(52.);
pub const EMPTY_TEXT_MAX_WIDTH: Pixels = px(320.);

// Details panel
pub const DETAILS_PADDING_TOP: Pixels = px(18.);
pub const DETAILS_PADDING_X: Pixels = px(18.);
pub const DETAILS_PADDING_BOTTOM: Pixels = px(96.);
pub const DETAILS_GAP: Pixels = px(16.);
pub const DETAILS_PREVIEW_HEIGHT: Pixels = px(128.);
pub const DETAILS_PREVIEW_RADIUS: Pixels = px(10.);
pub const DETAILS_SUBTITLE_MARGIN_TOP: Pixels = px(3.);
pub const DETAILS_PROPS_GAP: Pixels = px(10.);
pub const DETAILS_PROPS_PADDING_TOP: Pixels = px(14.);
pub const DETAILS_PROP_GAP: Pixels = px(12.);

// Welcome screen
pub const WELCOME_WIDTH: Pixels = px(380.);
pub const WELCOME_PADDING: Pixels = px(32.);
pub const WELCOME_GAP: Pixels = px(14.);
pub const WELCOME_TEXT_GAP: Pixels = px(6.);
pub const WELCOME_LOGO_SIZE: Pixels = px(44.);
pub const WELCOME_LOGO_RADIUS: Pixels = px(13.);
pub const WELCOME_LOGO_ICON_SIZE: Pixels = px(26.);
pub const WELCOME_BRAND_GAP: Pixels = px(12.);
pub const WELCOME_BUTTON_MARGIN_TOP: Pixels = px(6.);
pub const OUTLINE_BUTTON_HEIGHT: Pixels = px(32.);
pub const BUTTON_PADDING_X: Pixels = px(16.);
pub const OUTLINE_BUTTON_PADDING_X: Pixels = px(14.);

// Dialogs.
pub const DIALOG_WIDTH: Pixels = px(420.);
pub const DIALOG_PADDING: Pixels = px(20.);
pub const DIALOG_GAP: Pixels = px(10.);
pub const DIALOG_ACTIONS_MARGIN_TOP: Pixels = px(8.);
