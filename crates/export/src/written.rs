//! Written color-count instructions for crochet colorwork grids: row by
//! row for graphgan / tapestry charts, and diagonal row by row for corner
//! to corner (C2C). Both name colors by letter (`color_label`), the same
//! letters the legend text and the PDF color key use.
//!
//! Output is plain ASCII (the PDF uses a built-in WinAnsi font) and long
//! rows are wrapped onto indented continuation lines, so the text can go
//! straight onto a PDF page.

use abyssal_thread_core::ColorGrid;

/// Longest line the instructions produce before wrapping.
pub const WRAP_WIDTH: usize = 92;

/// The letter(s) for the color at `index` in `ColorGrid::palette` order:
/// A..Z, then AA, AB, ... (so 27+ colors never share a letter).
pub fn color_label(index: usize) -> String {
    let mut n = index;
    let mut out = Vec::new();
    loop {
        out.push(b'A' + (n % 26) as u8);
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// "A = #rrggbb (~ Name)" for every color, one per line.
pub fn color_key(grid: &ColorGrid) -> String {
    let mut out = String::new();
    for (i, c) in grid.palette().iter().enumerate() {
        out.push_str(&format!(
            "  {} = #{:02x}{:02x}{:02x}  (~ {})\n",
            color_label(i),
            c[0],
            c[1],
            c[2],
            crate::color_names::nearest_color_name(*c)
        ));
    }
    out
}

/// Run-length counts of `colors` as "3 A, 2 B, ...".
fn runs_text(colors: impl IntoIterator<Item = [u8; 3]>, palette: &[[u8; 3]]) -> String {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for c in colors {
        let idx = palette.iter().position(|&p| p == c).unwrap_or(0);
        match runs.last_mut() {
            Some((i, n)) if *i == idx => *n += 1,
            _ => runs.push((idx, 1)),
        }
    }
    runs.iter()
        .map(|&(i, n)| format!("{n} {}", color_label(i)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `prefix` followed by `body`, wrapped at `WRAP_WIDTH` on ", " boundaries
/// with continuation lines indented under the body.
fn wrapped(prefix: &str, body: &str) -> String {
    let indent = " ".repeat(prefix.len().min(24));
    let mut out = String::new();
    let mut line = prefix.to_string();
    let mut first_on_line = true;
    for (i, part) in body.split(", ").enumerate() {
        let sep = if i == 0 { "" } else { ", " };
        if !first_on_line && line.len() + sep.len() + part.len() > WRAP_WIDTH {
            out.push_str(line.trim_end());
            out.push_str(",\n");
            line = indent.clone();
            first_on_line = true;
        }
        if !first_on_line {
            line.push_str(sep);
        }
        line.push_str(part);
        first_on_line = false;
    }
    out.push_str(&line);
    out.push('\n');
    out
}

/// `text` word-wrapped at `WRAP_WIDTH`, ending in a newline.
fn prose(text: &str) -> String {
    let mut out = String::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.len() + 1 + word.len() > WRAP_WIDTH {
            out.push_str(&line);
            out.push('\n');
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    out.push_str(&line);
    out.push('\n');
    out
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// How a row-worked colorwork grid is read for written counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RowOptions {
    /// Row 1 is the bottom row of the chart (the usual way a blanket is
    /// worked) rather than the top one.
    pub from_bottom: bool,
    /// Row 1 is read from the right-hand edge (right-handed crochet).
    pub first_from_right: bool,
    /// Worked flat, turning every row, so the reading direction
    /// alternates; otherwise worked in the round, every row the same way.
    pub flat: bool,
}

impl Default for RowOptions {
    fn default() -> Self {
        RowOptions {
            from_bottom: true,
            first_from_right: true,
            flat: true,
        }
    }
}

/// Written color counts for every row of `grid`, worked in rows.
pub fn write_row_counts(grid: &ColorGrid, opts: RowOptions) -> String {
    let palette = grid.palette();
    let mut out = String::new();
    out.push_str(&format!(
        "Worked in rows: {} wide, {}.\n",
        plural(grid.width, "stitch", "stitches"),
        plural(grid.height, "row", "rows")
    ));
    let start = if opts.from_bottom { "bottom" } else { "top" };
    let side = |right: bool| if right { "right" } else { "left" };
    if opts.flat {
        out.push_str(&prose(&format!(
            "Row 1 is the {start} row of the chart, read from the {}; the direction \
             alternates every row (turn at the end of each row).",
            side(opts.first_from_right)
        )));
    } else {
        out.push_str(&prose(&format!(
            "Row 1 is the {start} row of the chart; every row is read from the {} \
             (worked in the round).",
            side(opts.first_from_right)
        )));
    }
    out.push_str("\nColors:\n");
    out.push_str(&color_key(grid));
    out.push('\n');
    for n in 0..grid.height {
        let y = if opts.from_bottom {
            grid.height - 1 - n
        } else {
            n
        };
        let from_right = if opts.flat && n % 2 == 1 {
            !opts.first_from_right
        } else {
            opts.first_from_right
        };
        let row = (0..grid.width).map(|x| grid.get(x, y));
        let body = if from_right {
            runs_text(row.rev(), &palette)
        } else {
            runs_text(row, &palette)
        };
        let prefix = format!("Row {} (from {}): ", n + 1, side(from_right));
        out.push_str(&wrapped(&prefix, &body));
    }
    out
}

/// Which bottom corner a C2C piece starts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum C2cStart {
    #[default]
    BottomRight,
    BottomLeft,
}

impl C2cStart {
    fn side(self) -> &'static str {
        match self {
            C2cStart::BottomRight => "right",
            C2cStart::BottomLeft => "left",
        }
    }

    fn far_side(self) -> &'static str {
        match self {
            C2cStart::BottomRight => "left",
            C2cStart::BottomLeft => "right",
        }
    }
}

/// The tiles of every C2C diagonal row of a `width` x `height` grid, as
/// grid `(x, y)` cells (row 0 at the top). Row 0 is the single starting
/// corner tile. Each row's tiles are listed moving up the chart (from the
/// bottom-or-far-side end to the top-or-start-side end).
pub fn c2c_diagonals(width: usize, height: usize, start: C2cStart) -> Vec<Vec<(usize, usize)>> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    (0..width + height - 1)
        .map(|d| c2c_row(width, height, start, d))
        .collect()
}

/// The tiles of C2C row `d` (0-based) alone, in `c2c_diagonals` order;
/// empty past the last row.
pub fn c2c_row(width: usize, height: usize, start: C2cStart, d: usize) -> Vec<(usize, usize)> {
    if width == 0 || height == 0 || d >= width + height - 1 {
        return Vec::new();
    }
    // u: tiles from the start side, v: tiles up from the bottom.
    let v_min = d.saturating_sub(width - 1);
    let v_max = d.min(height - 1);
    (v_min..=v_max)
        .map(|v| {
            let u = d - v;
            let x = match start {
                C2cStart::BottomRight => width - 1 - u,
                C2cStart::BottomLeft => u,
            };
            (x, height - 1 - v)
        })
        .collect()
}

/// The C2C row (0-based) and position within it (0-based, in the order
/// `c2c_diagonals` lists it) of cell `(x, y)`.
pub fn c2c_position(
    width: usize,
    height: usize,
    start: C2cStart,
    (x, y): (usize, usize),
) -> (usize, usize) {
    let u = match start {
        C2cStart::BottomRight => width - 1 - x,
        C2cStart::BottomLeft => x,
    };
    let v = height - 1 - y;
    let d = u + v;
    (d, v - d.saturating_sub(width - 1))
}

/// "Row 3" or "Rows 3-7".
fn rows_range(first: usize, last: usize) -> String {
    if first == last {
        format!("Row {first}")
    } else {
        format!("Rows {first}-{last}")
    }
}

/// Written C2C instructions: one line per diagonal row with its tile
/// colors, odd rows read upward and even rows downward, after a summary
/// of where to increase and decrease.
pub fn write_c2c(grid: &ColorGrid, start: C2cStart) -> String {
    let (w, h) = (grid.width, grid.height);
    let palette = grid.palette();
    let rows = c2c_diagonals(w, h, start);
    let mut out = String::new();
    out.push_str(&prose(&format!(
        "Corner to corner (C2C): {} wide, {} high, {}.",
        plural(w, "tile", "tiles"),
        plural(h, "tile", "tiles"),
        plural(rows.len(), "diagonal row", "diagonal rows")
    )));
    out.push_str(&prose(&format!(
        "Start at the bottom-{} corner of the chart. Each tile is one block of \
         ch 3 + 3 dc (UK: 3 tr).",
        start.side()
    )));
    let up = match start {
        C2cStart::BottomRight => "bottom-left to top-right",
        C2cStart::BottomLeft => "bottom-right to top-left",
    };
    let down = match start {
        C2cStart::BottomRight => "top-right to bottom-left",
        C2cStart::BottomLeft => "top-left to bottom-right",
    };
    out.push_str(&prose(&format!(
        "Odd rows are read along the diagonal from {up} (\"up\"); even rows from {down} (\"down\")."
    )));

    // Shaping summary, from how the row length changes.
    if !rows.is_empty() {
        let short = w.min(h);
        let long = w.max(h);
        out.push('\n');
        out.push_str(&prose(&format!(
            "{}: increase at both ends of every row.",
            rows_range(1, short)
        )));
        if long > short {
            let (inc_edge, dec_edge) = if w > h {
                ("bottom".to_string(), "top".to_string())
            } else {
                (start.side().to_string(), start.far_side().to_string())
            };
            out.push_str(&prose(&format!(
                "{}: increase along the {inc_edge} edge and decrease along the \
                 {dec_edge} edge (same tile count every row).",
                rows_range(short + 1, long)
            )));
        }
        if rows.len() > long {
            out.push_str(&prose(&format!(
                "{}: decrease at both ends of every row.",
                rows_range(long + 1, rows.len())
            )));
        }
    }

    out.push_str("\nColors:\n");
    out.push_str(&color_key(grid));
    out.push('\n');
    for (n, tiles) in rows.iter().enumerate() {
        let upward = n % 2 == 0;
        let colors: Vec<[u8; 3]> = tiles.iter().map(|&(x, y)| grid.get(x, y)).collect();
        let body = if upward {
            runs_text(colors, &palette)
        } else {
            runs_text(colors.into_iter().rev(), &palette)
        };
        let dir = if upward { "up" } else { "down" };
        let tiles_word = if tiles.len() == 1 { "tile" } else { "tiles" };
        let prefix = format!("Row {} ({dir}, {} {tiles_word}): ", n + 1, tiles.len());
        out.push_str(&wrapped(&prefix, &body));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: [u8; 3] = [255, 255, 255];
    const R: [u8; 3] = [200, 0, 0];

    #[test]
    fn labels_never_repeat() {
        assert_eq!(color_label(0), "A");
        assert_eq!(color_label(25), "Z");
        assert_eq!(color_label(26), "AA");
        assert_eq!(color_label(27), "AB");
        assert_eq!(color_label(51), "AZ");
        assert_eq!(color_label(52), "BA");
        let all: std::collections::HashSet<String> = (0..800).map(color_label).collect();
        assert_eq!(all.len(), 800);
    }

    /// 4 wide, 2 high: top row W W R R, bottom row R W W W.
    fn sample() -> ColorGrid {
        let mut g = ColorGrid::new(4, 2, W);
        g.set(2, 0, R);
        g.set(3, 0, R);
        g.set(0, 1, R);
        g
    }

    #[test]
    fn row_counts_start_at_the_bottom_right_and_alternate() {
        let text = write_row_counts(&sample(), RowOptions::default());
        // Palette order is first-seen: W = A, R = B.
        assert!(text.contains("A = #ffffff"), "{text}");
        // Row 1 = bottom row read from the right: W W W R.
        assert!(text.contains("Row 1 (from right): 3 A, 1 B\n"), "{text}");
        // Row 2 = top row read from the left: W W R R.
        assert!(text.contains("Row 2 (from left): 2 A, 2 B\n"), "{text}");
    }

    #[test]
    fn row_counts_in_the_round_keep_one_direction() {
        let opts = RowOptions {
            from_bottom: false,
            first_from_right: false,
            flat: false,
        };
        let text = write_row_counts(&sample(), opts);
        assert!(text.contains("Row 1 (from left): 2 A, 2 B\n"), "{text}");
        assert!(text.contains("Row 2 (from left): 1 B, 3 A\n"), "{text}");
    }

    #[test]
    fn long_rows_wrap_under_the_prefix() {
        let mut g = ColorGrid::new(200, 1, W);
        for x in (0..200).step_by(2) {
            g.set(x, 0, R);
        }
        let text = write_row_counts(&g, RowOptions::default());
        assert!(text.lines().all(|l| l.len() <= WRAP_WIDTH), "{text}");
        let row_lines: Vec<&str> = text
            .lines()
            .skip_while(|l| !l.starts_with("Row 1 ("))
            .collect();
        assert!(row_lines.len() > 1);
        assert!(row_lines[1].starts_with("    "), "{text}");
        // Nothing lost: 200 single-stitch runs.
        let runs: usize = row_lines
            .iter()
            .map(|l| l.matches(" A").count() + l.matches(" B").count())
            .sum();
        assert_eq!(runs, 200);
    }

    #[test]
    fn diagonals_cover_every_cell_once_and_grow_then_shrink() {
        for (w, h) in [(1, 1), (5, 3), (3, 5), (4, 4)] {
            for start in [C2cStart::BottomRight, C2cStart::BottomLeft] {
                let rows = c2c_diagonals(w, h, start);
                assert_eq!(rows.len(), w + h - 1);
                let mut seen = vec![0; w * h];
                for (d, row) in rows.iter().enumerate() {
                    let expect = (d + 1).min(w).min(h).min(w + h - 1 - d);
                    assert_eq!(row.len(), expect, "{w}x{h} row {d}");
                    for (k, &(x, y)) in row.iter().enumerate() {
                        seen[y * w + x] += 1;
                        assert_eq!(c2c_position(w, h, start, (x, y)), (d, k));
                    }
                }
                assert!(seen.iter().all(|&n| n == 1));
                // Row 0 is the starting corner.
                let corner = match start {
                    C2cStart::BottomRight => (w - 1, h - 1),
                    C2cStart::BottomLeft => (0, h - 1),
                };
                assert_eq!(rows[0], vec![corner]);
            }
        }
    }

    #[test]
    fn diagonal_tiles_run_upward() {
        // 3x3 from the bottom right: row 2 (index 1) goes from the tile
        // left of the corner up to the tile above it.
        let rows = c2c_diagonals(3, 3, C2cStart::BottomRight);
        assert_eq!(rows[1], vec![(1, 2), (2, 1)]);
        let rows = c2c_diagonals(3, 3, C2cStart::BottomLeft);
        assert_eq!(rows[1], vec![(1, 2), (0, 1)]);
    }

    #[test]
    fn c2c_text_lists_rows_alternating_direction() {
        // 3 wide x 2 high from the bottom right:
        //   top:    W R R
        //   bottom: R W W
        let mut g = ColorGrid::new(3, 2, W);
        g.set(1, 0, R);
        g.set(2, 0, R);
        g.set(0, 1, R);
        let text = write_c2c(&g, C2cStart::BottomRight);
        assert!(text.lines().all(|l| l.len() <= WRAP_WIDTH), "{text}");
        let flat = text.replace('\n', " ");
        assert!(text.contains("4 diagonal rows"), "{text}");
        // Palette: W = A, R = B (W is first-seen at (0,0)).
        // Row 1: corner (2,1) = W.
        assert!(text.contains("Row 1 (up, 1 tile): 1 A\n"), "{text}");
        // Row 2 up: (1,1) W, (2,0) R -> read down: R, W.
        assert!(text.contains("Row 2 (down, 2 tiles): 1 B, 1 A\n"), "{text}");
        // Row 3 up: (0,1) R, (1,0) R.
        assert!(text.contains("Row 3 (up, 2 tiles): 2 B\n"), "{text}");
        // Row 4: (0,0) W.
        assert!(text.contains("Row 4 (down, 1 tile): 1 A\n"), "{text}");
        assert!(flat.contains("Rows 1-2: increase at both ends"), "{text}");
        assert!(
            flat.contains("Row 3: increase along the bottom edge and decrease along the top edge"),
            "{text}"
        );
        assert!(text.contains("Row 4: decrease at both ends"), "{text}");
        assert!(text.is_ascii());
    }

    #[test]
    fn tall_c2c_increases_along_the_start_side() {
        let g = ColorGrid::new(2, 4, W);
        let text = write_c2c(&g, C2cStart::BottomLeft).replace('\n', " ");
        assert!(
            text.contains("increase along the left edge and decrease along the right edge"),
            "{text}"
        );
    }
}
