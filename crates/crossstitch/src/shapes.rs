//! Cells covered by simple drawn shapes - lines, rectangles and ellipses
//! between two corner cells - for the editors' shape tools. Pure grid
//! geometry: callers decide what to put in the cells.

/// Which shape a shape tool draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shape {
    Line,
    Rectangle,
    Ellipse,
}

/// The cells of `shape` dragged from cell `a` to cell `b` (inclusive),
/// filled or as an outline (lines ignore `filled`). With `constrain`, a
/// line snaps to horizontal, vertical or 45 degrees and the other shapes
/// become squares and circles, keeping `a` fixed. Sorted `(x, y)`, no
/// duplicates; may extend past the grid when constrained near an edge
/// (callers clip to their own size).
pub fn shape_cells(
    shape: Shape,
    a: (usize, usize),
    b: (usize, usize),
    filled: bool,
    constrain: bool,
) -> Vec<(usize, usize)> {
    let b = if constrain {
        constrained(shape, a, b)
    } else {
        b
    };
    let mut cells = match shape {
        Shape::Line => line(a, b),
        Shape::Rectangle => rectangle(a, b, filled),
        Shape::Ellipse => ellipse(a, b, filled),
    };
    cells.sort_unstable();
    cells.dedup();
    cells
}

/// `b` moved so the shape from `a` is square / on a 45-degree multiple.
fn constrained(shape: Shape, a: (usize, usize), b: (usize, usize)) -> (usize, usize) {
    let (dx, dy) = (b.0 as isize - a.0 as isize, b.1 as isize - a.1 as isize);
    let step = |from: usize, d: isize, len: isize| -> usize {
        let len = if d < 0 { -len } else { len };
        (from as isize + len).max(0) as usize
    };
    match shape {
        Shape::Line => {
            let (ax, ay) = (dx.abs(), dy.abs());
            // Within ~22.5 degrees of an axis, snap to it; otherwise 45.
            if ay * 5 < ax * 2 {
                (b.0, a.1)
            } else if ax * 5 < ay * 2 {
                (a.0, b.1)
            } else {
                let len = ax.max(ay);
                (step(a.0, dx, len), step(a.1, dy, len))
            }
        }
        Shape::Rectangle | Shape::Ellipse => {
            let len = dx.abs().max(dy.abs());
            (step(a.0, dx, len), step(a.1, dy, len))
        }
    }
}

/// Bresenham line from `a` to `b`, both ends included.
pub fn line(a: (usize, usize), b: (usize, usize)) -> Vec<(usize, usize)> {
    let (mut x, mut y) = (a.0 as isize, a.1 as isize);
    let (x1, y1) = (b.0 as isize, b.1 as isize);
    let dx = (x1 - x).abs();
    let dy = -(y1 - y).abs();
    let sx = if x < x1 { 1 } else { -1 };
    let sy = if y < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let mut out = Vec::with_capacity((dx.max(-dy) + 1) as usize);
    loop {
        out.push((x as usize, y as usize));
        if x == x1 && y == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
    out
}

fn bounds(a: (usize, usize), b: (usize, usize)) -> (usize, usize, usize, usize) {
    (a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1))
}

/// The rectangle with corners `a` and `b`.
pub fn rectangle(a: (usize, usize), b: (usize, usize), filled: bool) -> Vec<(usize, usize)> {
    let (x0, y0, x1, y1) = bounds(a, b);
    let mut out = Vec::new();
    for y in y0..=y1 {
        for x in x0..=x1 {
            if filled || x == x0 || x == x1 || y == y0 || y == y1 {
                out.push((x, y));
            }
        }
    }
    out
}

/// The ellipse inscribed in the rectangle with corners `a` and `b`.
///
/// A cell is inside when its center is within the ellipse through the
/// rectangle's outer edges; the outline is the inside cells with an
/// outside 4-neighbor (or on the bounding box), so it's one cell thick
/// and has no gaps.
pub fn ellipse(a: (usize, usize), b: (usize, usize), filled: bool) -> Vec<(usize, usize)> {
    let (x0, y0, x1, y1) = bounds(a, b);
    let (cx, cy) = ((x0 + x1 + 1) as f64 / 2.0, (y0 + y1 + 1) as f64 / 2.0);
    let (rx, ry) = ((x1 - x0 + 1) as f64 / 2.0, (y1 - y0 + 1) as f64 / 2.0);
    let inside = |x: isize, y: isize| -> bool {
        if x < x0 as isize || y < y0 as isize || x > x1 as isize || y > y1 as isize {
            return false;
        }
        let (px, py) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
        (px / rx).powi(2) + (py / ry).powi(2) <= 1.0 + 1e-9
    };
    let mut out = Vec::new();
    for y in y0..=y1 {
        for x in x0..=x1 {
            let (xi, yi) = (x as isize, y as isize);
            if !inside(xi, yi) {
                continue;
            }
            let edge = !inside(xi - 1, yi)
                || !inside(xi + 1, yi)
                || !inside(xi, yi - 1)
                || !inside(xi, yi + 1);
            if filled || edge {
                out.push((x, y));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_includes_both_ends_and_is_connected() {
        let cells = line((0, 0), (7, 3));
        assert_eq!(cells.first(), Some(&(0, 0)));
        assert_eq!(cells.last(), Some(&(7, 3)));
        assert_eq!(cells.len(), 8, "one cell per column for a shallow line");
        for w in cells.windows(2) {
            let (a, b) = (w[0], w[1]);
            assert!(a.0.abs_diff(b.0) <= 1 && a.1.abs_diff(b.1) <= 1);
        }
        // Reversed direction covers the same cells.
        let mut back = line((7, 3), (0, 0));
        back.sort_unstable();
        let mut fwd = cells.clone();
        fwd.sort_unstable();
        assert_eq!(back, fwd);
        assert_eq!(line((2, 2), (2, 2)), vec![(2, 2)]);
    }

    #[test]
    fn rectangle_outline_and_fill() {
        assert_eq!(rectangle((1, 1), (3, 3), true).len(), 9);
        let outline = rectangle((3, 3), (1, 1), false);
        assert_eq!(outline.len(), 8);
        assert!(!outline.contains(&(2, 2)));
    }

    #[test]
    fn ellipse_is_symmetric_and_outline_is_inside_fill() {
        let fill = shape_cells(Shape::Ellipse, (0, 0), (8, 4), true, false);
        let outline = shape_cells(Shape::Ellipse, (0, 0), (8, 4), false, false);
        assert!(outline.iter().all(|c| fill.contains(c)));
        assert!(outline.len() < fill.len());
        for &(x, y) in &fill {
            assert!(fill.contains(&(8 - x, y)), "left/right symmetric");
            assert!(fill.contains(&(x, 4 - y)), "top/bottom symmetric");
        }
        // Touches all four sides of its box, not the corners.
        assert!(fill.contains(&(4, 0)) && fill.contains(&(0, 2)));
        assert!(!fill.contains(&(0, 0)));
        // Degenerate boxes still draw something.
        assert_eq!(ellipse((3, 3), (3, 3), false), vec![(3, 3)]);
        assert_eq!(ellipse((0, 2), (4, 2), false).len(), 5);
    }

    #[test]
    fn constrain_snaps_lines_and_squares_shapes() {
        // Nearly horizontal -> horizontal.
        let h = shape_cells(Shape::Line, (0, 0), (10, 2), false, true);
        assert!(h.iter().all(|&(_, y)| y == 0));
        // Diagonal-ish -> exactly 45 degrees.
        let d = shape_cells(Shape::Line, (0, 0), (6, 5), false, true);
        assert!(d.contains(&(6, 6)));
        assert!(d.iter().all(|&(x, y)| x == y));
        // Rectangle -> square, dragging up-left from (5, 5).
        let sq = shape_cells(Shape::Rectangle, (5, 5), (2, 4), true, true);
        assert_eq!(sq.len(), 16);
        assert!(sq.contains(&(2, 2)));
    }
}
