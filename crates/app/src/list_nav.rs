//! Keyboard navigation of the listing: where a key moves the cursor.

/// A cursor movement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
}

/// The index the cursor moves to, or `None` when it stays (empty listing, or a
/// horizontal key in a single-column listing).
///
/// `current` is the cursor, `columns` the entries per visual row and `page`
/// the number of visual rows a Page key moves. With no cursor, a movement
/// starts at the first entry (or the last, for End).
pub fn target(
    step: Step,
    current: Option<usize>,
    count: usize,
    columns: usize,
    page: usize,
) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let (columns, last) = (columns.max(1), count - 1);
    let Some(current) = current.map(|index| index.min(last)) else {
        return Some(if step == Step::End { last } else { 0 });
    };
    let next = match step {
        Step::Home => 0,
        Step::End => last,
        Step::Left if columns > 1 => current.saturating_sub(1),
        Step::Right if columns > 1 => (current + 1).min(last),
        Step::Left | Step::Right => return None,
        Step::Up => current.saturating_sub(columns),
        Step::Down => down(current, last, columns, 1),
        Step::PageUp => current.saturating_sub(columns * page.max(1)),
        Step::PageDown => down(current, last, columns, page.max(1)),
    };
    Some(next)
}

/// `rows` visual rows down; a short last row is entered at its final entry.
fn down(current: usize, last: usize, columns: usize, rows: usize) -> usize {
    let wanted = current + columns * rows;
    if wanted <= last {
        wanted
    } else if current / columns < last / columns {
        last
    } else {
        current
    }
}

#[cfg(test)]
mod tests {
    use super::Step::*;
    use super::*;

    fn go(step: Step, current: usize, count: usize, columns: usize) -> Option<usize> {
        target(step, Some(current), count, columns, 5)
    }

    #[test]
    fn table_moves_one_row_and_stops_at_the_ends() {
        assert_eq!(go(Down, 3, 10, 1), Some(4));
        assert_eq!(go(Up, 3, 10, 1), Some(2));
        assert_eq!(go(Up, 0, 10, 1), Some(0));
        assert_eq!(go(Down, 9, 10, 1), Some(9));
    }

    #[test]
    fn table_ignores_left_and_right() {
        assert_eq!(go(Left, 3, 10, 1), None);
        assert_eq!(go(Right, 3, 10, 1), None);
    }

    #[test]
    fn grid_moves_by_column_and_by_one() {
        assert_eq!(go(Down, 1, 20, 4), Some(5));
        assert_eq!(go(Up, 5, 20, 4), Some(1));
        assert_eq!(go(Up, 2, 20, 4), Some(0));
        assert_eq!(go(Right, 3, 20, 4), Some(4));
        assert_eq!(go(Left, 4, 20, 4), Some(3));
        assert_eq!(go(Left, 0, 20, 4), Some(0));
        assert_eq!(go(Right, 19, 20, 4), Some(19));
    }

    #[test]
    fn down_into_a_short_last_row_lands_on_its_last_entry() {
        // 10 entries in 4 columns: rows are 0-3, 4-7, 8-9.
        assert_eq!(go(Down, 6, 10, 4), Some(9));
        assert_eq!(go(Down, 9, 10, 4), Some(9));
        assert_eq!(go(Down, 8, 10, 4), Some(8));
    }

    #[test]
    fn home_end_and_pages() {
        assert_eq!(go(Home, 7, 20, 4), Some(0));
        assert_eq!(go(End, 7, 20, 4), Some(19));
        assert_eq!(go(PageDown, 2, 100, 1), Some(7));
        assert_eq!(go(PageUp, 2, 100, 1), Some(0));
        assert_eq!(go(PageDown, 2, 100, 4), Some(22));
        assert_eq!(go(PageDown, 98, 100, 1), Some(99));
    }

    #[test]
    fn no_cursor_starts_at_the_first_entry() {
        assert_eq!(target(Down, None, 5, 1, 5), Some(0));
        assert_eq!(target(Up, None, 5, 1, 5), Some(0));
        assert_eq!(target(End, None, 5, 1, 5), Some(4));
    }

    #[test]
    fn empty_listing_has_nowhere_to_go() {
        assert_eq!(target(Down, None, 0, 1, 5), None);
        assert_eq!(target(Home, Some(3), 0, 1, 5), None);
    }

    #[test]
    fn a_stale_cursor_is_clamped() {
        assert_eq!(go(Up, 50, 10, 1), Some(8));
    }
}
