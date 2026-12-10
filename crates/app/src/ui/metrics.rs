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
pub const DIALOG_ACTIONS_GAP: Pixels = px(8.);
pub const DIALOG_SECTION_GAP: Pixels = px(6.);
pub const FIELD_HEIGHT: Pixels = px(34.);
pub const FIELD_PADDING_X: Pixels = px(10.);
pub const FOCUS_RING_WIDTH: Pixels = px(2.);
pub const SEGMENT_HEIGHT: Pixels = px(28.);
pub const SEGMENT_PADDING_X: Pixels = px(10.);
pub const SEGMENT_PADDING: Pixels = px(2.);
pub const SEGMENT_RADIUS: Pixels = px(6.);
pub const SHARE_ROW_GAP: Pixels = px(10.);
pub const SHARE_ICON_SIZE: Pixels = px(32.);
pub const TREE_HEIGHT: Pixels = px(264.);
pub const TREE_ROW_HEIGHT: Pixels = px(30.);
pub const TREE_INDENT: Pixels = px(16.);
pub const TREE_PADDING: Pixels = px(5.);
pub const TREE_CHEVRON_SIZE: Pixels = px(18.);
pub const TREE_CHEVRON_ICON_SIZE: Pixels = px(12.);
pub const TREE_ROW_GAP: Pixels = px(6.);

// Transfers popover
pub const TRANSFERS_TOP: Pixels = px(12.);
pub const TRANSFERS_RIGHT: Pixels = px(12.);
pub const TRANSFERS_WIDTH: Pixels = px(350.);
pub const TRANSFERS_HEADER_HEIGHT: Pixels = px(44.);
pub const TRANSFERS_HEADER_PADDING_LEFT: Pixels = px(14.);
pub const TRANSFERS_HEADER_PADDING_RIGHT: Pixels = px(6.);
pub const TRANSFERS_HEADER_GAP: Pixels = px(8.);
pub const TRANSFERS_CLOSE_SIZE: Pixels = px(28.);
pub const TRANSFERS_LIST_MAX_HEIGHT: Pixels = px(260.);
pub const TRANSFERS_LIST_PADDING_Y: Pixels = px(4.);
pub const TRANSFERS_EMPTY_PADDING: Pixels = px(20.);
pub const TRANSFER_PADDING_Y: Pixels = px(10.);
pub const TRANSFER_PADDING_LEFT: Pixels = px(14.);
pub const TRANSFER_PADDING_RIGHT: Pixels = px(8.);
pub const TRANSFER_GAP: Pixels = px(6.);
pub const TRANSFER_ROW_GAP: Pixels = px(8.);
pub const TRANSFER_STATUS_GAP: Pixels = px(4.);
pub const TRANSFER_ACTION_SIZE: Pixels = px(26.);
pub const TRANSFER_BAR_HEIGHT: Pixels = px(4.);
/// Duration of a progress bar's move to its new value.
pub const TRANSFER_BAR_ANIMATION: std::time::Duration = std::time::Duration::from_millis(400);
pub const ICON_SIZE_TRANSFER_CLOSE: Pixels = px(14.);
pub const ICON_SIZE_TRANSFER_MEDIA: Pixels = px(12.);
pub const ICON_SIZE_TRANSFER_STATE: Pixels = px(14.);
pub const ICON_SIZE_TRANSFER_DONE: Pixels = px(15.);
pub const ICON_STROKE_TRANSFER: f32 = 2.;

// Drop overlay
pub const DROP_INSET: Pixels = px(10.);
pub const DROP_BORDER: Pixels = px(2.);
pub const DROP_RADIUS: Pixels = px(10.);
pub const DROP_GAP: Pixels = px(10.);
pub const DROP_ICON_BOX: Pixels = px(56.);
pub const ICON_SIZE_DROP: Pixels = px(26.);
pub const DROP_TEXT_MAX_WIDTH: Pixels = px(340.);
pub const DROP_BUTTON_MARGIN_TOP: Pixels = px(6.);

// File table
pub const TABLE_ROW_HEIGHT: Pixels = px(40.);
/// Space kept free under the last row so the floating selection bar never
/// covers one; applied as blank rows because the list scrolls whole rows.
pub const TABLE_PADDING_BOTTOM: Pixels = px(96.);
pub const ROW_NAME_GAP: Pixels = px(12.);
pub const ICON_SIZE_CHECKBOX: Pixels = px(11.);
pub const FOLDER_GLYPH_WIDTH: Pixels = px(28.);
pub const FOLDER_GLYPH_HEIGHT: Pixels = px(20.);
pub const ICON_STROKE_ROW_FOLDER: f32 = 1.6;
pub const TAG_WIDTH: Pixels = px(28.);
pub const TAG_HEIGHT: Pixels = px(20.);
pub const TAG_RADIUS: Pixels = px(5.);
pub const TAG_FONT_SIZE: Pixels = px(8.5);
pub const TAG_LARGE_WIDTH: Pixels = px(66.);
pub const TAG_LARGE_HEIGHT: Pixels = px(46.);
pub const TAG_LARGE_RADIUS: Pixels = px(9.);
pub const TAG_LARGE_FONT_SIZE: Pixels = px(14.);
pub const NO_RESULTS_PADDING_Y: Pixels = px(56.);
/// Rows of the loading skeleton.
pub const SKELETON_ROWS: usize = 8;
pub const SKELETON_TAG_BAR_WIDTH: Pixels = px(28.);
pub const SKELETON_BAR_HEIGHT: Pixels = px(10.);
pub const SKELETON_BAR_RADIUS: Pixels = px(5.);
/// Widths of the skeleton's name bar, as a share of the column, cycled by row.
pub const SKELETON_NAME_WIDTHS: [f32; 4] = [0.55, 0.7, 0.45, 0.62];
pub const SKELETON_FIELD_SHARE: f32 = 0.6;
pub const SKELETON_PULSE: std::time::Duration = std::time::Duration::from_millis(1600);
pub const SKELETON_PULSE_MIN: f32 = 0.45;
pub const SKELETON_PULSE_MAX: f32 = 1.0;

// Toast
pub const TOAST_LEFT: Pixels = px(18.);
pub const TOAST_BOTTOM: Pixels = px(18.);
pub const TOAST_PADDING_LEFT: Pixels = px(14.);
pub const TOAST_PADDING_RIGHT: Pixels = px(8.);
pub const TOAST_PADDING_Y: Pixels = px(8.);
pub const TOAST_GAP: Pixels = px(10.);
pub const TOAST_RADIUS: Pixels = px(10.);
pub const TOAST_MAX_WIDTH: Pixels = px(440.);
pub const ICON_SIZE_TOAST: Pixels = px(16.);
pub const ICON_SIZE_DETAILS_MULTI: Pixels = px(34.);

// Floating selection bar
pub const SELECTION_BAR_BOTTOM: Pixels = px(18.);
pub const SELECTION_BAR_HEIGHT: Pixels = px(44.);
pub const SELECTION_BAR_PADDING_LEFT: Pixels = px(14.);
pub const SELECTION_BAR_PADDING_RIGHT: Pixels = px(6.);
pub const SELECTION_BAR_RADIUS: Pixels = px(11.);
pub const SELECTION_BAR_GAP: Pixels = px(2.);
pub const SELECTION_BAR_LABEL_MARGIN_RIGHT: Pixels = px(10.);
pub const SELECTION_BUTTON_HEIGHT: Pixels = px(32.);
pub const SELECTION_BUTTON_PADDING_X: Pixels = px(10.);
pub const SELECTION_BUTTON_RADIUS: Pixels = px(7.);
pub const SELECTION_BUTTON_GAP: Pixels = px(6.);
pub const SELECTION_SEPARATOR_HEIGHT: Pixels = px(20.);
pub const SELECTION_SEPARATOR_MARGIN_X: Pixels = px(4.);

// Context menu, inline rename and drag preview
/// Distance the context menu keeps from the window edges.
pub const CONTEXT_MENU_MARGIN: Pixels = px(8.);
pub const RENAME_INPUT_HEIGHT: Pixels = px(28.);
pub const RENAME_INPUT_PADDING_X: Pixels = px(8.);
pub const DRAG_PREVIEW_PADDING_X: Pixels = px(12.);
pub const DRAG_PREVIEW_PADDING_Y: Pixels = px(6.);
pub const DRAG_PREVIEW_MAX_WIDTH: Pixels = px(260.);
/// Offset of the drag preview from the cursor.
pub const DRAG_PREVIEW_OFFSET: Pixels = px(12.);
/// Bottom of the notice an action leaves, clear of the selection bar.
pub const TOAST_ACTION_BOTTOM: Pixels = px(72.);
