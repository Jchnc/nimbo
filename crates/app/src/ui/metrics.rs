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
pub const ICON_SIZE: Pixels = px(16.);
pub const ICON_SIZE_SMALL: Pixels = px(15.);
pub const ICON_SIZE_CHECK: Pixels = px(13.);
pub const ICON_SIZE_WINDOW: Pixels = px(10.);
pub const ICON_SIZE_EMPTY: Pixels = px(24.);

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
pub const SECTION_TITLE_PADDING_TOP: Pixels = px(18.);
pub const SECTION_TITLE_PADDING_X: Pixels = px(10.);
pub const SECTION_TITLE_PADDING_BOTTOM: Pixels = px(6.);
pub const FOOTER_GAP: Pixels = px(10.);
pub const FOOTER_PADDING_TOP: Pixels = px(10.);
pub const STORAGE_PADDING_X: Pixels = px(10.);
pub const STORAGE_GAP: Pixels = px(6.);
pub const STORAGE_PADDING_Y: Pixels = px(4.);
pub const STORAGE_BAR_HEIGHT: Pixels = px(6.);
pub const ACCOUNT_ROW_GAP: Pixels = px(10.);
pub const ACCOUNT_ROW_PADDING_TOP: Pixels = px(8.);
pub const AVATAR_SIZE: Pixels = px(30.);
pub const AVATAR_FONT_SIZE: Pixels = px(12.);
/// Gap between the footer row and a popover opening upward from it.
pub const POPOVER_GAP: Pixels = px(7.);

// Sidebar tree and storage
/// Left padding of a folder row at the first level.
pub const SIDEBAR_TREE_PADDING_LEFT: Pixels = px(4.);
/// Extra left padding per level of folders.
pub const SIDEBAR_TREE_INDENT: Pixels = px(14.);
/// The chevron's hit box (and the empty space where a folder has none).
pub const SIDEBAR_CHEVRON_SIZE: Pixels = px(20.);
pub const SIDEBAR_CHEVRON_ICON_SIZE: Pixels = px(12.);
pub const SIDEBAR_CHEVRON_GAP: Pixels = px(3.);
pub const SIDEBAR_CHEVRON_RADIUS: Pixels = px(5.);
pub const SIDEBAR_SECTION_GAP: Pixels = px(4.);
pub const STORAGE_SEGMENT_MIN_WIDTH: Pixels = px(3.);
pub const STORAGE_SEGMENT_GAP: Pixels = px(1.);
pub const STORAGE_TOOLTIP_WIDTH: Pixels = px(264.);
pub const STORAGE_TOOLTIP_PADDING: Pixels = px(14.);
pub const STORAGE_DOT_SIZE: Pixels = px(10.);
pub const STORAGE_DOT_RADIUS: Pixels = px(3.);
pub const STORAGE_LEGEND_SECTION_GAP: Pixels = px(12.);
pub const STORAGE_LEGEND_HEADING_GAP: Pixels = px(2.);
pub const STORAGE_LEGEND_AMOUNT_GAP: Pixels = px(6.);
pub const STORAGE_LEGEND_BAR_HEIGHT: Pixels = px(8.);
pub const STORAGE_LEGEND_ROW_HEIGHT: Pixels = px(26.);
pub const STORAGE_LEGEND_ROW_GAP: Pixels = px(10.);
pub const ACCOUNT_BUTTON_PADDING: Pixels = px(4.);
pub const ACCOUNT_BUTTON_GAP: Pixels = px(9.);

// Account menu
pub const ACCOUNT_MENU_ITEM_HEIGHT: Pixels = px(50.);
pub const ACCOUNT_MENU_WIDTH: Pixels = px(264.);
pub const ACCOUNT_ACTION_HEIGHT: Pixels = px(38.);
pub const AVATAR_SIZE_MENU: Pixels = px(30.);
pub const AVATAR_FONT_SIZE_MENU: Pixels = px(12.);

// Share dialog
pub const SHARE_WIDTH: Pixels = px(460.);
pub const SHARE_SECTION_GAP: Pixels = px(14.);
pub const SHARE_PEOPLE_MAX_HEIGHT: Pixels = px(148.);
pub const SHARE_PERSON_HEIGHT: Pixels = px(40.);
pub const SHARE_PERSON_GAP: Pixels = px(10.);
pub const SHARE_ACCESS_PADDING: Pixels = px(12.);

// Header
pub const HEADER_GAP: Pixels = px(6.);
pub const ICON_BUTTON_SIZE: Pixels = px(32.);
pub const ICON_BUTTON_PADDING_X: Pixels = px(8.);
pub const BREADCRUMB_GAP: Pixels = px(4.);
pub const BREADCRUMB_MARGIN_LEFT: Pixels = px(6.);
pub const BREADCRUMB_PADDING_X: Pixels = px(6.);
/// Widest a folder name in the breadcrumb gets before it is cut short.
pub const BREADCRUMB_CRUMB_MAX_WIDTH: Pixels = px(160.);
/// Narrowest the location gets; the search box gives up width before it does.
pub const BREADCRUMB_MIN_WIDTH: Pixels = px(160.);
/// Most the location claims from the search box to show the whole title.
pub const BREADCRUMB_TITLE_MAX_WIDTH: Pixels = px(220.);
/// Widest a folder name gets in the menu of folded folders.
pub const BREADCRUMB_MENU_MAX_WIDTH: Pixels = px(320.);
pub const SEARCH_WIDTH: Pixels = px(260.);
pub const SEARCH_MIN_WIDTH: Pixels = px(160.);

// Notice above a non-empty trash
pub const TRASH_NOTICE_GAP: Pixels = px(10.);
pub const TRASH_NOTICE_MARGIN_TOP: Pixels = px(8.);
pub const TRASH_NOTICE_MARGIN_BOTTOM: Pixels = px(4.);
pub const TRASH_NOTICE_PADDING_X: Pixels = px(14.);
pub const TRASH_NOTICE_PADDING_Y: Pixels = px(6.);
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
/// Room kept free at the right of the list for its scrollbar thumb.
pub const SCROLLBAR_GUTTER: Pixels = px(12.);
pub const TABLE_HEADER_HEIGHT: Pixels = px(36.);
pub const TABLE_CELL_PADDING_X: Pixels = px(12.);
pub const CHECKBOX_SIZE: Pixels = px(16.);
/// A table column: its share of the row, the narrowest it gets, and whether
/// it gives up width (cutting its text short) when the row is too narrow.
#[derive(Debug, Clone, Copy)]
pub struct Column {
    pub share: f32,
    pub min_width: Pixels,
    pub shrinks: bool,
}

pub const COLUMN_CHECK: Column = Column {
    share: 0.05,
    min_width: px(40.),
    shrinks: false,
};
pub const COLUMN_NAME: Column = Column {
    share: 0.45,
    min_width: px(0.),
    shrinks: true,
};
pub const COLUMN_MODIFIED: Column = Column {
    share: 0.20,
    min_width: px(120.),
    shrinks: false,
};
pub const COLUMN_TYPE: Column = Column {
    share: 0.18,
    min_width: px(0.),
    shrinks: true,
};
pub const COLUMN_SIZE: Column = Column {
    share: 0.12,
    min_width: px(96.),
    shrinks: false,
};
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
pub const FOLDER_GLYPH_HEIGHT: Pixels = px(20.);
pub const ICON_STROKE_ROW_FOLDER: f32 = 1.6;
pub const NO_RESULTS_PADDING_Y: Pixels = px(56.);
/// Rows of the loading skeleton.
pub const SKELETON_ROWS: usize = 8;
pub const SKELETON_ICON_RADIUS: Pixels = px(6.);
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

// Floating selection bar
pub const SELECTION_BAR_BOTTOM: Pixels = px(18.);
/// Least room kept between the bar and the sides of the list.
pub const SELECTION_BAR_INSET: Pixels = px(12.);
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

// File-type icons
/// How a file-type icon is drawn at one size. Strokes are in the 24-unit
/// space of the Lucide glyphs, so a larger icon gets proportionally thinner
/// lines.
#[derive(Debug, Clone, Copy)]
pub struct FileIconSpec {
    /// Width and height of the icon.
    pub size: Pixels,
    /// Stroke of the page or folder outline.
    pub outline_stroke: f32,
    /// Side of the type glyph as a share of `size`.
    pub glyph_share: f32,
    /// Stroke of the type glyph.
    pub glyph_stroke: f32,
}

pub const FILE_ICON_COMPACT: FileIconSpec = FileIconSpec {
    size: px(16.),
    outline_stroke: 1.9,
    glyph_share: 0.5,
    glyph_stroke: 2.8,
};
pub const FILE_ICON_ROW: FileIconSpec = FileIconSpec {
    size: px(24.),
    outline_stroke: 1.6,
    glyph_share: 0.5,
    glyph_stroke: 2.4,
};
pub const FILE_ICON_GRID: FileIconSpec = FileIconSpec {
    size: px(56.),
    outline_stroke: 1.05,
    glyph_share: 0.42,
    glyph_stroke: 2.,
};
pub const FILE_ICON_DETAILS: FileIconSpec = FileIconSpec {
    size: px(80.),
    outline_stroke: 0.85,
    glyph_share: 0.4,
    glyph_stroke: 1.7,
};
/// Vertical center of the glyph inside a page icon, as a share of its height;
/// it sits below the folded corner.
pub const FILE_ICON_PAGE_GLYPH_CENTER: f32 = 0.6;
/// The same inside a folder icon, centered on the folder body.
pub const FILE_ICON_FOLDER_GLYPH_CENTER: f32 = 0.56;
/// Side of the shortcut and sharing badges as a share of the icon size.
pub const FILE_ICON_BADGE_SHARE: f32 = 0.46;
/// Arrow inside the shortcut badge, as a share of the badge.
pub const FILE_ICON_BADGE_GLYPH_SHARE: f32 = 0.7;
pub const FILE_ICON_BADGE_STROKE: f32 = 3.;
/// Offset of the shortcut badge past the icon's bottom-right corner, as a
/// share of the icon size.
pub const FILE_ICON_BADGE_OVERHANG: f32 = 0.04;
/// Icons stacked in the multi-selection preview, and the offset between them.
pub const DETAILS_STACK_MAX: usize = 3;
pub const DETAILS_STACK_OFFSET: Pixels = px(14.);

// View modes, sortable headers and marquee selection
pub const COMPACT_ROW_HEIGHT: Pixels = px(30.);
/// Sort arrow beside the active column title.
pub const SORT_ARROW_SIZE: Pixels = px(13.);
pub const SORT_ARROW_STROKE: f32 = 2.2;
pub const SORT_HEADER_GAP: Pixels = px(4.);
/// The grid is measured in plain `f32` pixels: its arithmetic is shared with
/// hit-testing (see `geometry`).
pub const GRID_CARD_MIN_WIDTH: f32 = 148.;
pub const GRID_CARD_HEIGHT: f32 = 148.;
pub const GRID_GAP: f32 = 12.;
pub const GRID_PADDING: f32 = 12.;
pub const GRID_CARD_PADDING: Pixels = px(10.);
pub const GRID_CARD_GAP: Pixels = px(8.);
pub const GRID_CARD_RADIUS: Pixels = px(10.);
/// The square that centers the icon (or preview) of a card.
pub const GRID_CARD_PREVIEW: Pixels = px(76.);
/// Checkbox in the top-left corner of a card.
pub const GRID_CARD_CHECK_INSET: Pixels = px(8.);
pub const GRID_NAME_LINES: usize = 2;
/// The sort button above the grid.
pub const GRID_TOOLBAR_GAP: Pixels = px(8.);
pub const GRID_SORT_HEIGHT: Pixels = px(28.);
pub const GRID_SORT_PADDING_X: Pixels = px(10.);
/// Distance from the list's top and bottom edge where a marquee starts to
/// scroll it, the fastest scroll in pixels per tick, and the time per tick.
pub const MARQUEE_EDGE: f32 = 40.;
pub const MARQUEE_MAX_STEP: f32 = 28.;
pub const MARQUEE_TICK: std::time::Duration = std::time::Duration::from_millis(16);
/// Icon of the view mode switcher.
pub const VIEW_SWITCH_ICON_SIZE: Pixels = px(15.);
pub const VIEW_SWITCH_WIDTH: Pixels = px(32.);
pub const GRID_NAME_LINE_HEIGHT: Pixels = px(18.);

// Update notice in the sidebar footer
pub const UPDATE_CARD_GAP: Pixels = px(8.);
pub const UPDATE_CARD_PADDING: Pixels = px(10.);

// Session state and loading placeholders
/// How much of a restored window's title strip must be on a display, in both
/// directions, for the window to be reachable.
pub const WINDOW_MIN_VISIBLE: Pixels = px(120.);
/// Cards per row of the grid skeleton are those of the real layout; this is
/// how many rows of them stand in for the listing.
pub const SKELETON_GRID_ROWS: usize = 3;
/// Placeholder rows under a folder whose subfolders are being read, in the
/// sidebar tree and in the move dialog.
pub const SKELETON_TREE_ROWS: usize = 2;
/// Placeholder rows of a whole tree that is still loading (the root level).
pub const SKELETON_TREE_ROOT_ROWS: usize = 6;
/// Widths of the name bar of a tree placeholder row, cycled by row.
pub const SKELETON_TREE_WIDTHS: [f32; 4] = [0.55, 0.4, 0.65, 0.5];
/// Placeholder rows of the people list of the share dialog.
pub const SKELETON_PERSON_ROWS: usize = 2;
pub const SKELETON_PERSON_NAME_SHARE: f32 = 0.45;
pub const SKELETON_PERSON_ROLE_WIDTH: Pixels = px(56.);
/// Width of the placeholder of a property value in the details panel.
pub const SKELETON_VALUE_WIDTH: Pixels = px(88.);
/// Width of the placeholder of the storage summary, as a share of the card.
pub const SKELETON_STORAGE_TEXT_SHARE: f32 = 0.7;
/// Width of the placeholder of the "free up space" link under the bar.
pub const SKELETON_STORAGE_LINK_SHARE: f32 = 0.45;
pub const SKELETON_GRID_NAME_SHARE: f32 = 0.6;

// Window controls
/// The three controls together, from the window's right edge.
pub const WINDOW_CONTROLS_WIDTH: Pixels = px(3. * 46. + 8.);

// Path bar, command palette and advanced search
/// Padding of the message under the path bar when a path cannot be followed.
pub const PATH_ERROR_PADDING: Pixels = px(10.);

// Advanced search filters
/// Removable tag of an active filter, and the cross inside it.
pub const CHIP_HEIGHT: Pixels = px(24.);
pub const CHIP_PADDING_X: Pixels = px(10.);
pub const CHIP_REMOVE_INSET: Pixels = px(4.);
pub const CHIP_REMOVE_SIZE: Pixels = px(16.);
pub const CHIP_ICON_SIZE: Pixels = px(12.);
pub const CHIP_GAP: Pixels = px(6.);
/// Row of chips above the listing.
pub const CHIPS_BAR_GAP: Pixels = px(8.);
pub const CHIPS_BAR_MARGIN_TOP: Pixels = px(8.);
pub const CHIPS_BAR_MARGIN_BOTTOM: Pixels = px(4.);
/// Each of the two columns of the filter menu.
pub const FILTER_MENU_COLUMN_WIDTH: Pixels = px(232.);
pub const FILTER_MENU_COLUMN_GAP: Pixels = px(6.);

// Command palette
pub const PALETTE_WIDTH: Pixels = px(580.);
/// Gap between the window's top edge and the palette.
pub const PALETTE_TOP_OFFSET: Pixels = px(84.);
pub const PALETTE_INPUT_HEIGHT: Pixels = px(46.);
pub const PALETTE_INPUT_PADDING_X: Pixels = px(14.);
pub const PALETTE_INPUT_GAP: Pixels = px(10.);
pub const PALETTE_LIST_MAX_HEIGHT: Pixels = px(380.);
pub const PALETTE_LIST_PADDING: Pixels = px(6.);
pub const PALETTE_ROW_HEIGHT: Pixels = px(36.);
pub const PALETTE_ROW_PADDING_X: Pixels = px(10.);
pub const PALETTE_ROW_GAP: Pixels = px(10.);
pub const PALETTE_SECTION_PADDING_TOP: Pixels = px(8.);
pub const PALETTE_FOOTER_HEIGHT: Pixels = px(30.);
pub const PALETTE_FOOTER_GAP: Pixels = px(14.);

// Free up space view
/// The strip above the list: tabs, summary and the select-copies button.
pub const CLEANUP_TOOLBAR_GAP: Pixels = px(12.);
pub const CLEANUP_TOOLBAR_PADDING_Y: Pixels = px(10.);
/// Columns of the cleanup list: the name, and the folder in place of the type.
pub const CLEANUP_COLUMN_NAME: Column = Column {
    share: 0.47,
    min_width: px(0.),
    shrinks: true,
};
pub const CLEANUP_COLUMN_LOCATION: Column = Column {
    share: 0.20,
    min_width: px(0.),
    shrinks: true,
};
/// The date column, narrower than the table's: the dates here are short.
pub const CLEANUP_COLUMN_MODIFIED: Column = Column {
    share: 0.16,
    min_width: px(104.),
    shrinks: false,
};
/// Text of a group header: how many copies and what they would free.
pub const CLEANUP_GROUP_GAP: Pixels = px(10.);
/// The "free up space" link under the storage bar.
pub const STORAGE_LINK_GAP: Pixels = px(6.);
pub const STORAGE_LINK_MARGIN_TOP: Pixels = px(2.);
/// Between the tabs row and the summary line below it.
pub const CLEANUP_SUMMARY_GAP: Pixels = px(8.);

// App Lock: the toggle switch, the lock screen and the security dialog
pub const SWITCH_WIDTH: Pixels = px(34.);
pub const SWITCH_HEIGHT: Pixels = px(20.);
pub const SWITCH_INSET: Pixels = px(2.);
pub const SWITCH_KNOB: Pixels = px(14.);
/// The Nimbo mark above the lock card's identity block.
pub const LOCK_MARK_SIZE: Pixels = px(52.);
pub const LOCK_CARD_WIDTH: Pixels = px(380.);
pub const LOCK_CARD_PADDING: Pixels = px(32.);
pub const LOCK_CARD_GAP: Pixels = px(16.);
/// Between the avatar and the name, and between the name and the email.
pub const LOCK_IDENTITY_GAP: Pixels = px(8.);
pub const AVATAR_SIZE_LOCK: Pixels = px(56.);
pub const AVATAR_FONT_SIZE_LOCK: Pixels = px(20.);
/// Between the controls that unlock: Hello button, divider, field, button.
pub const LOCK_FORM_GAP: Pixels = px(10.);
/// Between the lines of an unlock error.
pub const LOCK_ERROR_GAP: Pixels = px(2.);
pub const LOCK_LINKS_GAP: Pixels = px(14.);
pub const ICON_SIZE_LOCK_ERROR: Pixels = px(14.);
/// Between the alert icon and the text of an unlock error.
pub const LOCK_ERROR_ICON_GAP: Pixels = px(6.);
/// Lowers the alert icon to the text's first line.
pub const LOCK_ERROR_ICON_NUDGE: Pixels = px(1.);
pub const ICON_SIZE_REVEAL: Pixels = px(15.);
pub const REVEAL_BUTTON_SIZE: Pixels = px(26.);
/// The account switcher listed under the lock card.
pub const LOCK_SWITCHER_WIDTH: Pixels = px(380.);
pub const LOCK_SWITCHER_ROW_HEIGHT: Pixels = px(40.);
pub const LOCK_SWITCHER_GAP: Pixels = px(10.);
pub const LOCK_SWITCHER_MARGIN_TOP: Pixels = px(12.);
pub const AVATAR_SIZE_SWITCHER: Pixels = px(24.);
pub const AVATAR_FONT_SIZE_SWITCHER: Pixels = px(10.);
/// How often the "try again in" clock of the lock screen ticks.
pub const LOCK_COUNTDOWN_TICK: std::time::Duration = std::time::Duration::from_secs(1);
/// The wrong-password shake: how far it swings, how many times and how long.
pub const LOCK_SHAKE_AMPLITUDE: f32 = 9.;
pub const LOCK_SHAKE_SWINGS: f32 = 3.;
pub const LOCK_SHAKE_DURATION: std::time::Duration = std::time::Duration::from_millis(380);
/// The lock button in the sidebar footer, as a bordered square like the other footer buttons.
pub const ICON_SIZE_FOOTER_LOCK: Pixels = px(15.);
/// Security dialog.
pub const SECURITY_WIDTH: Pixels = px(500.);
pub const SECURITY_BODY_MAX_HEIGHT: Pixels = px(430.);
pub const SECURITY_SECTION_GAP: Pixels = px(14.);
pub const SECURITY_ROW_GAP: Pixels = px(12.);
pub const SECURITY_ROW_MIN_HEIGHT: Pixels = px(40.);
pub const SECURITY_ROW_PADDING_Y: Pixels = px(6.);
pub const SECURITY_GROUP_PADDING: Pixels = px(14.);
pub const SECURITY_FIELDS_GAP: Pixels = px(10.);
pub const SECURITY_HEADER_ICON_SIZE: Pixels = px(40.);
pub const SECURITY_HEADER_ICON_RADIUS: Pixels = px(12.);
pub const SECURITY_HEADER_GAP: Pixels = px(12.);
pub const ICON_SIZE_SECURITY_HEADER: Pixels = px(20.);
/// Segments of the password strength meter.
pub const STRENGTH_SEGMENT_HEIGHT: Pixels = px(4.);
pub const STRENGTH_SEGMENT_GAP: Pixels = px(4.);
pub const STRENGTH_ROW_GAP: Pixels = px(10.);
/// The bar that follows encrypting or decrypting the cache.
pub const LOCK_PROGRESS_HEIGHT: Pixels = px(6.);
pub const LOCK_PROGRESS_GAP: Pixels = px(12.);
/// Minutes offered for "lock after", and failures offered for "erase after".
pub const IDLE_MINUTES_CHOICES: [u32; 5] = [1, 5, 15, 30, 60];
pub const WIPE_FAILURES_CHOICES: [u32; 3] = [5, 10, 20];
