//! Rectangular pieces of a chart for select / copy / cut / paste, and
//! flipping or rotating them.
//!
//! A `Clip` holds everything inside a rectangle of squares - full and
//! part stitches, plus backstitch lines and knots lying entirely within
//! it - in coordinates relative to the rectangle's top-left. It carries
//! its own copy of the colors it uses, so it can be pasted into a chart
//! whose palette has changed since (or into a different chart): pasting
//! adds any missing colors.
//!
//! Flips and rotations work on corners: every part stitch is described by
//! the corner(s) it fills, so moving the corners moves the stitch,
//! whatever its shape.

use crate::chart::{Backstitch, Chart, Corner, Diagonal, Floss, Knot, Partial};
use std::collections::BTreeMap;

/// A rectangle of squares on a chart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

impl Region {
    /// The rectangle spanning squares `a` and `b`, in either order.
    pub fn spanning(a: (usize, usize), b: (usize, usize)) -> Self {
        Region {
            x: a.0.min(b.0),
            y: a.1.min(b.1),
            width: a.0.abs_diff(b.0) + 1,
            height: a.1.abs_diff(b.1) + 1,
        }
    }

    pub fn contains(&self, (x, y): (usize, usize)) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }

    /// Whether grid point `p` (half-square units) is on or inside the
    /// rectangle's outline.
    fn contains_point(&self, (px, py): (u32, u32)) -> bool {
        let (x0, y0) = (2 * self.x as u32, 2 * self.y as u32);
        let (x1, y1) = (x0 + 2 * self.width as u32, y0 + 2 * self.height as u32);
        (x0..=x1).contains(&px) && (y0..=y1).contains(&py)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    pub width: usize,
    pub height: usize,
    /// Row-major; indices into `palette`.
    pub cells: Vec<Option<u16>>,
    /// Keyed `(y, x)` like `Chart::partials`.
    pub partials: BTreeMap<(usize, usize), Partial>,
    /// Half-square units, relative to the clip's top-left corner.
    pub backstitches: Vec<Backstitch>,
    pub knots: Vec<Knot>,
    /// The source chart's palette when copied.
    pub palette: Vec<Floss>,
}

/// A corner-to-corner map describing a flip or rotation.
type CornerMap = fn(Corner) -> Corner;

fn flip_h_corner(c: Corner) -> Corner {
    match c {
        Corner::TopLeft => Corner::TopRight,
        Corner::TopRight => Corner::TopLeft,
        Corner::BottomLeft => Corner::BottomRight,
        Corner::BottomRight => Corner::BottomLeft,
    }
}

fn flip_v_corner(c: Corner) -> Corner {
    match c {
        Corner::TopLeft => Corner::BottomLeft,
        Corner::BottomLeft => Corner::TopLeft,
        Corner::TopRight => Corner::BottomRight,
        Corner::BottomRight => Corner::TopRight,
    }
}

fn rotate_cw_corner(c: Corner) -> Corner {
    match c {
        Corner::TopLeft => Corner::TopRight,
        Corner::TopRight => Corner::BottomRight,
        Corner::BottomRight => Corner::BottomLeft,
        Corner::BottomLeft => Corner::TopLeft,
    }
}

/// The corner a split triangle contains (inverse of `Partial::split_side`).
fn triangle_corner(diagonal: Diagonal, is_first: bool) -> Corner {
    match (diagonal, is_first) {
        (Diagonal::Slash, true) => Corner::TopLeft,
        (Diagonal::Slash, false) => Corner::BottomRight,
        (Diagonal::Backslash, true) => Corner::BottomLeft,
        (Diagonal::Backslash, false) => Corner::TopRight,
    }
}

/// The diagonal running through `corner` (and the opposite corner).
fn diagonal_through(corner: Corner) -> Diagonal {
    match corner {
        Corner::BottomLeft | Corner::TopRight => Diagonal::Slash,
        Corner::TopLeft | Corner::BottomRight => Diagonal::Backslash,
    }
}

fn transform_partial(p: &Partial, map: CornerMap) -> Partial {
    match p {
        Partial::Half { diagonal, floss } => {
            // A `/` half stitch runs bottom-left to top-right.
            let end = match diagonal {
                Diagonal::Slash => Corner::BottomLeft,
                Diagonal::Backslash => Corner::TopLeft,
            };
            Partial::Half {
                diagonal: diagonal_through(map(end)),
                floss: *floss,
            }
        }
        Partial::Split {
            diagonal,
            first,
            second,
        } => {
            let (a, a_first) = Partial::split_side(map(triangle_corner(*diagonal, true)));
            let (_, b_first) = Partial::split_side(map(triangle_corner(*diagonal, false)));
            debug_assert_ne!(a_first, b_first);
            let (mut new_first, mut new_second) = (None, None);
            for (is_first, v) in [(a_first, *first), (b_first, *second)] {
                if is_first {
                    new_first = v;
                } else {
                    new_second = v;
                }
            }
            Partial::Split {
                diagonal: a,
                first: new_first,
                second: new_second,
            }
        }
        Partial::Quarters(q) => {
            let mut out = [None; 4];
            for c in Corner::ALL {
                out[map(c) as usize] = q[c as usize];
            }
            Partial::Quarters(out)
        }
    }
}

impl Clip {
    /// Everything in `region` of `chart` (clamped to the chart).
    pub fn copy(chart: &Chart, region: Region) -> Clip {
        let region = clamp(chart, region);
        let (w, h) = (region.width, region.height);
        let mut cells = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                cells.push(chart.get(region.x + x, region.y + y));
            }
        }
        let partials = chart
            .partials
            .iter()
            .filter(|(&(y, x), _)| region.contains((x, y)))
            .map(|(&(y, x), p)| ((y - region.y, x - region.x), p.clone()))
            .collect();
        let (ox, oy) = (2 * region.x as u32, 2 * region.y as u32);
        let shift = |(x, y): (u32, u32)| (x - ox, y - oy);
        let backstitches = chart
            .backstitches
            .iter()
            .filter(|b| region.contains_point(b.from) && region.contains_point(b.to))
            .map(|b| Backstitch {
                from: shift(b.from),
                to: shift(b.to),
                floss: b.floss,
            })
            .collect();
        let knots = chart
            .knots
            .iter()
            .filter(|k| region.contains_point(k.at))
            .map(|k| Knot {
                at: shift(k.at),
                floss: k.floss,
            })
            .collect();
        Clip {
            width: w,
            height: h,
            cells,
            partials,
            backstitches,
            knots,
            palette: chart.palette.clone(),
        }
    }

    /// Whether the clip holds nothing at all.
    pub fn is_empty(&self) -> bool {
        self.cells.iter().all(Option::is_none)
            && self.partials.is_empty()
            && self.backstitches.is_empty()
            && self.knots.is_empty()
    }

    /// Mirrored left to right.
    pub fn flipped_horizontally(&self) -> Clip {
        let (w, h) = (self.width, self.height);
        self.transformed(
            w,
            h,
            |x, y| (w - 1 - x, y),
            |(px, py)| (2 * w as u32 - px, py),
            flip_h_corner,
        )
    }

    /// Mirrored top to bottom.
    pub fn flipped_vertically(&self) -> Clip {
        let (w, h) = (self.width, self.height);
        self.transformed(
            w,
            h,
            |x, y| (x, h - 1 - y),
            |(px, py)| (px, 2 * h as u32 - py),
            flip_v_corner,
        )
    }

    /// Turned a quarter turn clockwise (width and height swap).
    pub fn rotated_clockwise(&self) -> Clip {
        let (w, h) = (self.width, self.height);
        self.transformed(
            h,
            w,
            |x, y| (h - 1 - y, x),
            |(px, py)| (2 * h as u32 - py, px),
            rotate_cw_corner,
        )
    }

    fn transformed(
        &self,
        new_w: usize,
        new_h: usize,
        cell: impl Fn(usize, usize) -> (usize, usize),
        point: impl Fn((u32, u32)) -> (u32, u32),
        corner: CornerMap,
    ) -> Clip {
        let mut cells = vec![None; new_w * new_h];
        for y in 0..self.height {
            for x in 0..self.width {
                let (nx, ny) = cell(x, y);
                cells[ny * new_w + nx] = self.cells[y * self.width + x];
            }
        }
        let partials = self
            .partials
            .iter()
            .map(|(&(y, x), p)| {
                let (nx, ny) = cell(x, y);
                ((ny, nx), transform_partial(p, corner))
            })
            .collect();
        Clip {
            width: new_w,
            height: new_h,
            cells,
            partials,
            backstitches: self
                .backstitches
                .iter()
                .map(|b| Backstitch {
                    from: point(b.from),
                    to: point(b.to),
                    floss: b.floss,
                })
                .collect(),
            knots: self
                .knots
                .iter()
                .map(|k| Knot {
                    at: point(k.at),
                    floss: k.floss,
                })
                .collect(),
            palette: self.palette.clone(),
        }
    }
}

fn clamp(chart: &Chart, r: Region) -> Region {
    let x = r.x.min(chart.width);
    let y = r.y.min(chart.height);
    Region {
        x,
        y,
        width: r.width.min(chart.width - x),
        height: r.height.min(chart.height - y),
    }
}

impl Chart {
    /// Removes everything in `region`: stitches in its squares, and
    /// backstitch lines and knots lying entirely within it.
    pub fn clear_region(&mut self, region: Region) {
        let region = clamp(self, region);
        for y in region.y..region.y + region.height {
            for x in region.x..region.x + region.width {
                self.clear_square(x, y);
            }
        }
        self.backstitches
            .retain(|b| !(region.contains_point(b.from) && region.contains_point(b.to)));
        self.knots.retain(|k| !region.contains_point(k.at));
    }

    /// Stamps `clip` with its top-left square at `(x, y)` (which may be
    /// off the chart: anything landing outside is dropped). Empty squares
    /// in the clip leave what's underneath alone. Colors the chart doesn't
    /// have yet are added. Returns whether anything changed.
    pub fn paste(&mut self, clip: &Clip, x: isize, y: isize) -> bool {
        let before = (
            self.cells.clone(),
            self.partials.clone(),
            self.backstitches.clone(),
            self.knots.clone(),
            self.palette.len(),
        );
        // Map the clip's palette to this chart's, adding only colors the
        // clip actually uses.
        let mut used = vec![false; clip.palette.len()];
        let mut mark = |i: u16| {
            if let Some(u) = used.get_mut(i as usize) {
                *u = true;
            }
        };
        clip.cells.iter().flatten().for_each(|&i| mark(i));
        clip.partials
            .values()
            .flat_map(Partial::flosses)
            .for_each(&mut mark);
        clip.backstitches.iter().for_each(|b| mark(b.floss));
        clip.knots.iter().for_each(|k| mark(k.floss));
        let mapping: Vec<Option<u16>> = clip
            .palette
            .iter()
            .zip(&used)
            .map(|(f, &u)| u.then(|| self.add_floss(f.clone())))
            .collect();
        let map = |i: u16| mapping.get(i as usize).copied().flatten();

        let target = |cx: usize, cy: usize| -> Option<(usize, usize)> {
            let (tx, ty) = (x + cx as isize, y + cy as isize);
            (tx >= 0 && ty >= 0 && (tx as usize) < self.width && (ty as usize) < self.height)
                .then_some((tx as usize, ty as usize))
        };
        let mut squares = Vec::new();
        for cy in 0..clip.height {
            for cx in 0..clip.width {
                if let (Some(i), Some(t)) = (clip.cells[cy * clip.width + cx], target(cx, cy)) {
                    squares.push((t, map(i)));
                }
            }
        }
        let mut parts = Vec::new();
        for (&(cy, cx), p) in &clip.partials {
            if let (Some(t), Some(p)) = (target(cx, cy), p.map_floss(map)) {
                parts.push((t, p));
            }
        }
        for ((tx, ty), v) in squares {
            self.set(tx, ty, v);
        }
        for ((tx, ty), p) in parts {
            self.set_partial(tx, ty, p);
        }

        let (max_x, max_y) = (2 * self.width as i64, 2 * self.height as i64);
        let shift = |(px, py): (u32, u32)| -> Option<(u32, u32)> {
            let (nx, ny) = (px as i64 + 2 * x as i64, py as i64 + 2 * y as i64);
            ((0..=max_x).contains(&nx) && (0..=max_y).contains(&ny))
                .then_some((nx as u32, ny as u32))
        };
        for b in &clip.backstitches {
            if let (Some(from), Some(to), Some(floss)) = (shift(b.from), shift(b.to), map(b.floss))
            {
                let dup = self.backstitches.iter().any(|o| {
                    o.floss == floss
                        && ((o.from, o.to) == (from, to) || (o.from, o.to) == (to, from))
                });
                if !dup {
                    self.backstitches.push(Backstitch { from, to, floss });
                }
            }
        }
        for k in &clip.knots {
            if let (Some(at), Some(floss)) = (shift(k.at), map(k.floss)) {
                match self.knots.iter_mut().find(|o| o.at == at) {
                    Some(o) => o.floss = floss,
                    None => self.knots.push(Knot { at, floss }),
                }
            }
        }
        before.0 != self.cells
            || before.1 != self.partials
            || before.2 != self.backstitches
            || before.3 != self.knots
            || before.4 != self.palette.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::threads::find_dmc;

    fn chart() -> Chart {
        let mut c = Chart::new(6, 4);
        c.add_floss(Floss::from_thread(find_dmc("310").unwrap(), 'X'));
        c.add_floss(Floss::from_thread(find_dmc("666").unwrap(), 'O'));
        c
    }

    fn region(x: usize, y: usize, width: usize, height: usize) -> Region {
        Region {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn region_spans_two_corners_in_any_order() {
        assert_eq!(Region::spanning((3, 1), (1, 2)), region(1, 1, 3, 2));
        assert_eq!(Region::spanning((2, 2), (2, 2)), region(2, 2, 1, 1));
    }

    #[test]
    fn copy_takes_only_what_is_inside_and_makes_it_relative() {
        let mut c = chart();
        c.set(1, 1, Some(0));
        c.set(4, 3, Some(1)); // outside
        c.set_partial(
            2,
            1,
            Partial::Half {
                diagonal: Diagonal::Slash,
                floss: 1,
            },
        );
        c.backstitches.push(Backstitch {
            from: (2, 2),
            to: (6, 4),
            floss: 0,
        }); // inside
        c.backstitches.push(Backstitch {
            from: (2, 2),
            to: (10, 2),
            floss: 0,
        }); // leaves it
        c.knots.push(Knot {
            at: (3, 3),
            floss: 1,
        });
        let clip = Clip::copy(&c, region(1, 1, 2, 1));
        assert_eq!((clip.width, clip.height), (2, 1));
        assert_eq!(clip.cells, vec![Some(0), None]);
        assert!(clip.partials.contains_key(&(0, 1)));
        assert_eq!(clip.backstitches.len(), 1);
        assert_eq!(clip.backstitches[0].from, (0, 0));
        assert_eq!(clip.backstitches[0].to, (4, 2));
        assert_eq!(
            clip.knots,
            vec![Knot {
                at: (1, 1),
                floss: 1
            }]
        );
    }

    #[test]
    fn copy_clamps_to_the_chart() {
        let clip = Clip::copy(&chart(), region(4, 2, 10, 10));
        assert_eq!((clip.width, clip.height), (2, 2));
    }

    #[test]
    fn paste_offsets_skips_empty_squares_and_drops_what_falls_off() {
        let mut c = chart();
        c.set(0, 0, Some(1));
        let mut src = chart();
        src.set(0, 0, Some(0));
        src.set(1, 1, Some(0));
        let clip = Clip::copy(&src, region(0, 0, 2, 2));
        // Empty (1,0) of the clip lands on (5,0)... and (1,1) on (5,1).
        assert!(c.paste(&clip, 4, 0));
        assert_eq!(c.get(4, 0), Some(0));
        assert_eq!(c.get(5, 1), Some(0));
        assert_eq!(c.get(0, 0), Some(1), "untouched");
        // Hanging off the left/top edge.
        assert!(c.paste(&clip, -1, -1));
        assert_eq!(c.get(0, 0), Some(0));
    }

    #[test]
    fn paste_adds_missing_colors_and_reuses_existing_ones() {
        let mut src = Chart::new(2, 1);
        let green = src.add_floss(Floss::from_thread(find_dmc("699").unwrap(), 'G'));
        let black = src.add_floss(Floss::from_thread(find_dmc("310").unwrap(), 'X'));
        src.set(0, 0, Some(green));
        src.set(1, 0, Some(black));
        let clip = Clip::copy(&src, region(0, 0, 2, 1));
        let mut c = chart(); // has 310 at 0 and 666 at 1
        c.paste(&clip, 0, 0);
        assert_eq!(c.palette.len(), 3);
        assert_eq!(c.palette[2].code, "699");
        assert_eq!(c.get(0, 0), Some(2));
        assert_eq!(c.get(1, 0), Some(0));
    }

    #[test]
    fn clear_region_removes_stitches_lines_and_knots_inside() {
        let mut c = chart();
        c.set(1, 1, Some(0));
        c.set(3, 1, Some(0));
        c.backstitches.push(Backstitch {
            from: (2, 2),
            to: (4, 2),
            floss: 0,
        });
        c.knots.push(Knot {
            at: (8, 2),
            floss: 0,
        });
        c.clear_region(region(0, 0, 2, 2));
        assert_eq!(c.get(1, 1), None);
        assert_eq!(c.get(3, 1), Some(0));
        assert!(c.backstitches.is_empty());
        assert_eq!(c.knots.len(), 1);
    }

    /// The color of the triangle/quarter containing each corner of
    /// square (x, y) in `clip`, for checking transforms geometrically.
    fn corner_colors(clip: &Clip, x: usize, y: usize) -> [Option<u16>; 4] {
        let mut out = [None; 4];
        for c in Corner::ALL {
            out[c as usize] = match clip.partials.get(&(y, x)) {
                Some(Partial::Split {
                    diagonal,
                    first,
                    second,
                }) => {
                    let (d, is_first) = Partial::split_side(c);
                    if d == *diagonal {
                        if is_first {
                            *first
                        } else {
                            *second
                        }
                    } else {
                        None
                    }
                }
                Some(Partial::Quarters(q)) => q[c as usize],
                _ => None,
            };
        }
        out
    }

    #[test]
    fn flips_and_rotation_move_cells_and_part_stitch_corners() {
        let mut c = chart();
        c.set(0, 0, Some(0));
        // Top-left triangle in 0, bottom-right in 1.
        c.set_partial(
            1,
            0,
            Partial::Split {
                diagonal: Diagonal::Slash,
                first: Some(0),
                second: Some(1),
            },
        );
        c.set_partial(2, 0, Partial::Quarters([Some(0), None, None, Some(1)]));
        c.set_partial(
            0,
            1,
            Partial::Half {
                diagonal: Diagonal::Slash,
                floss: 1,
            },
        );
        let clip = Clip::copy(&c, region(0, 0, 3, 2));
        use Corner::*;
        let at = |cl: &Clip, x, y, corner: Corner| corner_colors(cl, x, y)[corner as usize];

        let h = clip.flipped_horizontally();
        assert_eq!(h.cells[2], Some(0));
        assert_eq!(at(&h, 1, 0, TopRight), Some(0));
        assert_eq!(at(&h, 1, 0, BottomLeft), Some(1));
        assert_eq!(at(&h, 0, 0, TopRight), Some(0));
        assert_eq!(at(&h, 0, 0, BottomLeft), Some(1));
        assert!(matches!(
            h.partials[&(1, 2)],
            Partial::Half {
                diagonal: Diagonal::Backslash,
                ..
            }
        ));

        let v = clip.flipped_vertically();
        assert_eq!(v.cells[3], Some(0)); // (0,0) -> (0,1)
        assert_eq!(at(&v, 1, 1, BottomLeft), Some(0));
        assert_eq!(at(&v, 1, 1, TopRight), Some(1));
        assert!(matches!(
            v.partials[&(0, 0)],
            Partial::Half {
                diagonal: Diagonal::Backslash,
                ..
            }
        ));

        let r = clip.rotated_clockwise();
        assert_eq!((r.width, r.height), (2, 3));
        assert_eq!(r.cells[1], Some(0)); // (0,0) -> (1,0)
                                         // Square (1,0) -> (1,1): its top-left triangle is now top-right.
        assert_eq!(at(&r, 1, 1, TopRight), Some(0));
        assert_eq!(at(&r, 1, 1, BottomLeft), Some(1));
        // Half "/" turns into "\".
        assert!(matches!(
            r.partials[&(0, 0)],
            Partial::Half {
                diagonal: Diagonal::Backslash,
                ..
            }
        ));

        // Four quarter turns, and two flips each way, get back the original.
        let full = r
            .rotated_clockwise()
            .rotated_clockwise()
            .rotated_clockwise();
        assert_eq!(full, clip);
        assert_eq!(h.flipped_horizontally(), clip);
        assert_eq!(v.flipped_vertically(), clip);
    }

    #[test]
    fn transforms_move_backstitch_and_knots() {
        let mut c = chart();
        c.backstitches.push(Backstitch {
            from: (0, 0),
            to: (2, 0),
            floss: 0,
        });
        c.knots.push(Knot {
            at: (1, 1),
            floss: 0,
        });
        let clip = Clip::copy(&c, region(0, 0, 3, 2)); // 6 x 4 half-units
        let h = clip.flipped_horizontally();
        assert_eq!(
            (h.backstitches[0].from, h.backstitches[0].to),
            ((6, 0), (4, 0))
        );
        assert_eq!(h.knots[0].at, (5, 1));
        let r = clip.rotated_clockwise(); // new size 2 x 3 -> 4 x 6 half-units
        assert_eq!(
            (r.backstitches[0].from, r.backstitches[0].to),
            ((4, 0), (4, 2))
        );
        assert_eq!(r.knots[0].at, (3, 1));
    }
}
