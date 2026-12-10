//! Where the entries of the open listing sit, in the coordinates of the
//! scrolled content. Pure arithmetic shared by drawing, marquee selection and
//! keyboard navigation, so what is hit-tested is exactly what is drawn.

/// An axis-aligned rectangle; `right >= left` and `bottom >= top`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    /// The rectangle spanned by two corners, in any order.
    pub fn from_corners(a: (f32, f32), b: (f32, f32)) -> Self {
        Self {
            left: a.0.min(b.0),
            top: a.1.min(b.1),
            right: a.0.max(b.0),
            bottom: a.1.max(b.1),
        }
    }

    pub fn intersects(&self, other: &Rect) -> bool {
        self.left < other.right
            && other.left < self.right
            && self.top < other.bottom
            && other.top < self.bottom
    }
}

/// The cards of the grid view: how many fit a row and how big each is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridLayout {
    pub columns: usize,
    /// Width of one card; cards stretch to use the whole row.
    pub card_width: f32,
    pub card_height: f32,
    pub gap: f32,
    /// Space left and right of the cards.
    pub padding: f32,
}

impl GridLayout {
    /// The layout for a viewport `width` wide: as many cards of at least
    /// `min_card_width` as fit, stretched to fill the row.
    pub fn for_width(
        width: f32,
        min_card_width: f32,
        card_height: f32,
        gap: f32,
        padding: f32,
    ) -> Self {
        let usable = (width - 2. * padding).max(min_card_width);
        let columns = (((usable + gap) / (min_card_width + gap)).floor() as usize).max(1);
        let card_width = (usable - gap * (columns - 1) as f32) / columns as f32;
        Self {
            columns,
            card_width,
            card_height,
            gap,
            padding,
        }
    }

    /// Height of one row of cards, including the gap below it.
    pub fn row_height(&self) -> f32 {
        self.card_height + self.gap
    }

    /// Rows needed for `count` entries.
    pub fn row_count(&self, count: usize) -> usize {
        count.div_ceil(self.columns)
    }

    /// The area card `index` occupies. Half the gap is left above each card,
    /// so rows are symmetric and the first one clears the toolbar.
    pub fn card_rect(&self, index: usize) -> Rect {
        let (row, column) = (index / self.columns, index % self.columns);
        let left = self.padding + column as f32 * (self.card_width + self.gap);
        let top = row as f32 * self.row_height() + self.gap / 2.;
        Rect {
            left,
            top,
            right: left + self.card_width,
            bottom: top + self.card_height,
        }
    }
}

/// How the entries are arranged.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Arrangement {
    /// One full-width row per entry.
    Rows {
        height: f32,
    },
    Grid(GridLayout),
}

impl Arrangement {
    /// Entries per visual row: how far Up and Down move the cursor.
    pub fn columns(&self) -> usize {
        match self {
            Self::Rows { .. } => 1,
            Self::Grid(grid) => grid.columns,
        }
    }

    /// Height of one visual row.
    pub fn row_height(&self) -> f32 {
        match self {
            Self::Rows { height } => *height,
            Self::Grid(grid) => grid.row_height(),
        }
    }

    /// The visual row holding entry `index`.
    pub fn row_of(&self, index: usize) -> usize {
        index / self.columns()
    }

    /// Indices of the entries (of `count`) that `area` touches, ascending. A
    /// row is hit by its whole width; a card only by its own rectangle.
    pub fn hits(&self, area: &Rect, count: usize) -> Vec<usize> {
        if count == 0 || area.bottom <= 0. {
            return Vec::new();
        }
        let row_height = self.row_height();
        let first_row = (area.top.max(0.) / row_height).floor() as usize;
        let last_row = (area.bottom / row_height).ceil() as usize;
        let columns = self.columns();
        let first = first_row * columns;
        let end = (last_row * columns).min(count);
        match self {
            Self::Rows { height } => (first..end)
                .filter(|index| {
                    let top = *index as f32 * height;
                    area.top < top + height && top < area.bottom
                })
                .collect(),
            Self::Grid(grid) => (first..end)
                .filter(|index| area.intersects(&grid.card_rect(*index)))
                .collect(),
        }
    }
}

/// Pointer travel before a press on empty space becomes a marquee, so a plain
/// click is not mistaken for a tiny drag.
pub const MARQUEE_THRESHOLD: f32 = 4.;

/// Whether the pointer moved far enough from `from` to start a marquee.
pub fn past_threshold(from: (f32, f32), to: (f32, f32)) -> bool {
    (to.0 - from.0).abs() >= MARQUEE_THRESHOLD || (to.1 - from.1).abs() >= MARQUEE_THRESHOLD
}

/// How far the list scrolls per tick while a marquee is dragged with the
/// pointer at `y` (relative to the top of a viewport `height` tall): zero
/// away from the edges, negative (up) or positive (down) within `edge` of
/// them, faster the closer to or beyond the edge, up to `max_step`.
pub fn autoscroll_step(y: f32, height: f32, edge: f32, max_step: f32) -> f32 {
    if y < edge {
        let depth = ((edge - y) / edge).clamp(0., 2.);
        -(depth * max_step * 0.5).max(1.)
    } else if y > height - edge {
        let depth = ((y - (height - edge)) / edge).clamp(0., 2.);
        (depth * max_step * 0.5).max(1.)
    } else {
        0.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> GridLayout {
        GridLayout {
            columns: 3,
            card_width: 100.,
            card_height: 80.,
            gap: 10.,
            padding: 10.,
        }
    }

    #[test]
    fn grid_columns_follow_the_width() {
        let layout = |width| GridLayout::for_width(width, 100., 80., 10., 10.);
        assert_eq!(layout(120.).columns, 1);
        assert_eq!(layout(10. + 100. + 10. + 100. + 10. - 1.).columns, 1);
        assert_eq!(layout(10. + 100. + 10. + 100. + 10.).columns, 2);
        assert_eq!(layout(1000.).columns, 9);
        // Never zero columns, whatever the width.
        assert_eq!(layout(0.).columns, 1);
    }

    #[test]
    fn grid_cards_stretch_to_fill_the_row() {
        let layout = GridLayout::for_width(1000., 100., 80., 10., 10.);
        let last = layout.card_rect(layout.columns - 1);
        assert!((last.right - (1000. - 10.)).abs() < 0.01);
        assert!(layout.card_width >= 100.);
    }

    #[test]
    fn grid_rows_round_up() {
        let layout = grid();
        assert_eq!(layout.row_count(0), 0);
        assert_eq!(layout.row_count(3), 1);
        assert_eq!(layout.row_count(4), 2);
    }

    #[test]
    fn card_rects_sit_on_a_regular_lattice() {
        let layout = grid();
        assert_eq!(
            layout.card_rect(4),
            Rect {
                left: 120.,
                top: 95.,
                right: 220.,
                bottom: 175.
            }
        );
    }

    #[test]
    fn marquee_over_rows_hits_every_row_it_crosses() {
        let rows = Arrangement::Rows { height: 40. };
        let area = Rect::from_corners((500., 50.), (600., 130.));
        assert_eq!(rows.hits(&area, 100), [1, 2, 3]);
        // Touching an edge exactly does not hit the neighbour.
        let area = Rect::from_corners((0., 40.), (10., 80.));
        assert_eq!(rows.hits(&area, 100), [1]);
    }

    #[test]
    fn marquee_is_clipped_to_the_listing() {
        let rows = Arrangement::Rows { height: 40. };
        let area = Rect::from_corners((0., -500.), (10., 70.));
        assert_eq!(rows.hits(&area, 100), [0, 1]);
        let area = Rect::from_corners((0., 70.), (10., 9000.));
        assert_eq!(rows.hits(&area, 3), [1, 2]);
        assert!(rows.hits(&area, 0).is_empty());
        let above = Rect::from_corners((0., -50.), (10., -10.));
        assert!(rows.hits(&above, 10).is_empty());
    }

    #[test]
    fn marquee_over_cards_needs_to_touch_a_card() {
        let arrangement = Arrangement::Grid(grid());
        // Inside the gap between the first two cards: nothing.
        let gap = Rect::from_corners((111., 10.), (119., 20.));
        assert!(arrangement.hits(&gap, 10).is_empty());
        // Across the first row, from the second card to the third.
        let row = Rect::from_corners((150., 10.), (250., 20.));
        assert_eq!(arrangement.hits(&row, 10), [1, 2]);
        // A rectangle spanning two rows and two columns.
        let block = Rect::from_corners((50., 50.), (150., 120.));
        assert_eq!(arrangement.hits(&block, 10), [0, 1, 3, 4]);
        // The last, partial row only has the cards that exist.
        let tail = Rect::from_corners((0., 280.), (400., 300.));
        assert_eq!(arrangement.hits(&tail, 10), [9]);
    }

    #[test]
    fn rows_of_entries_follow_the_column_count() {
        let grid = Arrangement::Grid(grid());
        assert_eq!((grid.columns(), grid.row_of(7)), (3, 2));
        assert_eq!(Arrangement::Rows { height: 30. }.row_of(7), 7);
    }

    #[test]
    fn small_pointer_travel_is_a_click_not_a_marquee() {
        assert!(!past_threshold((10., 10.), (12., 13.)));
        assert!(past_threshold((10., 10.), (10., 14.)));
        assert!(past_threshold((10., 10.), (5., 10.)));
    }

    #[test]
    fn autoscroll_speeds_up_near_the_edges_and_rests_inside() {
        assert_eq!(autoscroll_step(200., 400., 40., 30.), 0.);
        let slow = autoscroll_step(30., 400., 40., 30.);
        let fast = autoscroll_step(0., 400., 40., 30.);
        assert!(slow < 0. && fast < slow);
        let down = autoscroll_step(390., 400., 40., 30.);
        assert!(down > 0.);
        // Past the edge of the viewport it caps instead of running away.
        assert_eq!(
            autoscroll_step(-5000., 400., 40., 30.),
            autoscroll_step(-40., 400., 40., 30.)
        );
    }
}
