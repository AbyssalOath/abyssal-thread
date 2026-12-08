//! A Stitch-Fiddle-style pixel paint grid for colorwork/image-derived
//! patterns: a palette of colors down the top, and a paintable grid below.
//!
//! IMPORTANT PERFORMANCE NOTE: the first version of this file rendered one
//! interactive egui widget *per cell* (`allocate_exact_size` +
//! `Sense::click_and_drag()` inside a nested per-row/per-column loop). For
//! a 200x150 image-import grid that's 30,000 individual widgets, every one
//! of them re-evaluated and hit-tested on *every single frame* at 60fps -
//! this pegged a CPU core and nearly locked up the reporting machine. The
//! fix below renders the entire grid as a single GPU texture (one upload,
//! only when a cell actually changes) displayed via one `Painter::image`
//! call, and handles click/drag painting through exactly one interactive
//! region, mapping the pointer position to a cell index arithmetically
//! instead of via per-cell widgets. This is O(1) widgets regardless of
//! grid size instead of O(width * height).

use super::edit::{self, EditCommand, EditState};
use abyssal_thread_core::{ColorGrid, WorkStyle};
use abyssal_thread_crossstitch::{Region, Shape};
use abyssal_thread_export::{C2cStart, RowOptions};
use abyssal_thread_imageimport::{Dither, ResizeFilter};
use eframe::egui::{self, Color32, ColorImage, TextureHandle, TextureOptions};
use image::DynamicImage;
use std::sync::Mutex;

/// Zoom limits, in screen px per cell; 100% is `DEFAULT_CELL_PX`.
const DEFAULT_CELL_PX: f32 = 14.0;
const MIN_CELL_PX: f32 = 2.0;
const MAX_CELL_PX: f32 = 60.0;

/// Whether the canvas-size controls are driven by direct stitch counts or
/// by a desired finished size (converted through the gauge below). Mirrors
/// `image_import::SizeMode` - kept as a separate copy rather than a shared
/// type so this module stays self-contained, consistent with how
/// `image_import.rs` and this file are already independent GUI modules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SizeMode {
    Stitches,
    Inches,
}

/// Whether clicking/dragging paints just the cell under the pointer, or
/// flood-fills the whole contiguous same-color region it belongs to
/// (classic "paint bucket" behavior).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PaintMode {
    Pixel,
    Bucket,
    /// Eyedropper: click a cell to select its color.
    Pick,
    /// Drag a rectangle to copy, cut, move, flip or rotate.
    Select,
    /// Drag out a line, rectangle or ellipse.
    Shape(Shape),
}

/// A copied rectangle of a crochet grid.
#[derive(Debug, Clone, PartialEq)]
struct GridClip {
    width: usize,
    height: usize,
    /// Row-major; `None` leaves the cell underneath alone (the gaps
    /// around Text tool lettering).
    cells: Vec<Option<[u8; 3]>>,
}

impl GridClip {
    /// The cells in `r` (clamped to the grid).
    fn copy(grid: &ColorGrid, r: Region) -> Self {
        let r = clamp(grid, r);
        let mut cells = Vec::with_capacity(r.width * r.height);
        for y in r.y..r.y + r.height {
            for x in r.x..r.x + r.width {
                cells.push(Some(grid.get(x, y)));
            }
        }
        GridClip {
            width: r.width,
            height: r.height,
            cells,
        }
    }

    fn remapped(
        &self,
        new_w: usize,
        new_h: usize,
        to: impl Fn(usize, usize) -> (usize, usize),
    ) -> Self {
        let mut cells = vec![None; new_w * new_h];
        for y in 0..self.height {
            for x in 0..self.width {
                let (nx, ny) = to(x, y);
                cells[ny * new_w + nx] = self.cells[y * self.width + x];
            }
        }
        GridClip {
            width: new_w,
            height: new_h,
            cells,
        }
    }

    fn flipped_horizontally(&self) -> Self {
        let w = self.width;
        self.remapped(w, self.height, |x, y| (w - 1 - x, y))
    }

    fn flipped_vertically(&self) -> Self {
        let h = self.height;
        self.remapped(self.width, h, |x, y| (x, h - 1 - y))
    }

    fn rotated_clockwise(&self) -> Self {
        let h = self.height;
        self.remapped(h, self.width, |x, y| (h - 1 - y, x))
    }
}

fn clamp(grid: &ColorGrid, r: Region) -> Region {
    let (x, y) = (r.x.min(grid.width), r.y.min(grid.height));
    Region {
        x,
        y,
        width: r.width.min(grid.width - x),
        height: r.height.min(grid.height - y),
    }
}

/// The crochet grid clipboard (separate from the chart editor's, since
/// the two hold different kinds of patterns). In-app only.
static CLIPBOARD: Mutex<Option<GridClip>> = Mutex::new(None);

fn clipboard() -> Option<GridClip> {
    CLIPBOARD.lock().ok().and_then(|c| c.clone())
}

fn set_clipboard(clip: GridClip) {
    if let Ok(mut c) = CLIPBOARD.lock() {
        *c = Some(clip);
    }
}

/// Pointer state for the Select mode.
#[derive(Default)]
struct SelectInput {
    pressed: bool,
    down: bool,
    released: bool,
    clicked: bool,
    secondary_clicked: bool,
    shift: bool,
}

/// Marks a `ColorworkGridState` as a filet-crochet mesh chart rather than
/// an arbitrary-palette colorwork/graphgan panel: exactly two colors
/// (block/space), with mesh-specific math (foundation chain, written
/// block/space row instructions - see `abyssal_thread_export::filet`)
/// available instead of free palette editing. A filet grid still IS a
/// `ColorGrid` and still goes through the same DSL/3D-view bridge every
/// other colorwork pattern does (`abyssal_thread_lang::color_grid_to_dsl` /
/// `StitchGraph::from_color_grid`) - that bridge models one single crochet
/// per cell, which is a simplified stand-in for the actual dc+chain mesh
/// structure, not a literal one. The paint grid, PDF chart, and written
/// instructions below are the accurate representation; treat the DSL/3D
/// tabs as a rough preview for a filet pattern, not a source of truth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FiletColors {
    pub block: [u8; 3],
    pub space: [u8; 3],
}

pub struct ColorworkGridState {
    pub grid: ColorGrid,
    pub palette: Vec<[u8; 3]>,
    pub selected: usize,
    /// Swatch currently being edited in the color picker, kept as
    /// persistent state so the picker doesn't reset every frame.
    pub new_color: [u8; 3],
    paint_mode: PaintMode,
    /// The mode to go back to after a one-off eyedropper pick.
    mode_before_pick: PaintMode,
    /// Screen px per cell.
    cell_px: f32,
    /// Paint mirrored across the vertical / horizontal center line.
    mirror_x: bool,
    mirror_y: bool,
    /// Scroll position to apply next frame (zoom-at-pointer, pan, Fit).
    scroll_to: Option<egui::Vec2>,
    /// Size of the grid's visible area last frame, for "Fit".
    view_size: egui::Vec2,
    /// The selected rectangle (Select mode).
    selection: Option<Region>,
    /// Cell where an in-progress shape drag started, and where the
    /// pointer last was.
    shape_anchor: Option<(usize, usize)>,
    shape_end: (usize, usize),
    shape_filled: bool,
    text_stamp: super::text_stamp::TextStamp,
    /// Cell where an in-progress selection drag started.
    sel_anchor: Option<(usize, usize)>,
    /// A copied piece following the pointer, waiting to be placed.
    pasting: Option<GridClip>,
    /// Feedback from the last selection/clipboard command.
    edit_note: String,
    /// Cached render of the whole grid. Rebuilt only when `texture_dirty`
    /// is set (i.e. a cell actually changed color) - most frames do zero
    /// texture uploads.
    texture: Option<TextureHandle>,
    texture_dirty: bool,
    size_mode: SizeMode,
    gauge_sts_per_4in: f32,
    gauge_rows_per_4in: f32,
    desired_width_in: f32,
    desired_height_in: f32,
    /// Staged width/height (stitches) for the "Canvas size" controls -
    /// separate from `grid.width`/`grid.height` so typing in the field
    /// doesn't resize the canvas on every keystroke; `resize_canvas` is
    /// what actually applies these.
    pending_width: u32,
    pending_height: u32,
    /// The original photo, if this pattern came from Image Import - kept so
    /// `resize_canvas` can re-render from source at the new size (matching
    /// Image Import's own resize behavior) instead of just cropping/padding
    /// the already-quantized grid. `None` for a hand-painted/blank-started
    /// canvas, where crop/pad (the only thing possible without a source) is
    /// the correct and only option anyway.
    source_image: Option<DynamicImage>,
    colors: usize,
    filter: ResizeFilter,
    /// Shading used when re-rendering from `source_image`.
    dither: Dither,
    /// `Some` when this is a filet mesh chart - see `FiletColors`.
    pub filet: Option<FiletColors>,
    /// Rows (graphgan) or corner to corner. Saved in the pattern file;
    /// `GoblinApp::recompile_from_dsl` keeps it in step with the text.
    pub style: WorkStyle,
    /// How the written instructions read the chart (not saved).
    pub c2c_start: C2cStart,
    pub row_options: RowOptions,
    /// The last written instructions and what they were made from, so
    /// the open panel doesn't rebuild them every frame.
    written_cache: Option<(u64, String)>,
    fill_threshold: u8,
    invert_threshold: bool,
}

impl ColorworkGridState {
    pub fn from_grid(grid: ColorGrid) -> Self {
        let mut palette = grid.palette();
        if palette.is_empty() {
            palette.push([255, 255, 255]);
        }
        let mut state = Self {
            grid,
            palette,
            selected: 0,
            new_color: [128, 128, 128],
            paint_mode: PaintMode::Pixel,
            mode_before_pick: PaintMode::Pixel,
            cell_px: DEFAULT_CELL_PX,
            mirror_x: false,
            mirror_y: false,
            scroll_to: None,
            view_size: egui::Vec2::ZERO,
            selection: None,
            shape_anchor: None,
            shape_end: (0, 0),
            shape_filled: false,
            text_stamp: Default::default(),
            sel_anchor: None,
            pasting: None,
            edit_note: String::new(),
            texture: None,
            texture_dirty: true,
            size_mode: SizeMode::Stitches,
            gauge_sts_per_4in: 16.0,
            gauge_rows_per_4in: 16.0,
            desired_width_in: 0.0,
            desired_height_in: 0.0,
            pending_width: 0,
            pending_height: 0,
            source_image: None,
            colors: 4,
            filter: ResizeFilter::Nearest,
            dither: Dither::None,
            filet: None,
            style: WorkStyle::Rows,
            c2c_start: C2cStart::default(),
            row_options: RowOptions::default(),
            written_cache: None,
            fill_threshold: 128,
            invert_threshold: false,
        };
        state.sync_pending_from_grid();
        state.sync_inches_from_stitches();
        state
    }

    /// Like `from_grid`, but also keeps the original source image (and the
    /// color count/resize filter Image Import used) so `resize_canvas` can
    /// re-render from source instead of cropping/padding. Used by
    /// `GoblinApp::load_color_grid` when a grid arrives via "Send to Grid
    /// editor" from the Image Import or Text Import tab. `filet` carries
    /// through Filet mode (and the threshold settings that produced this
    /// grid, so `resize_canvas` re-thresholds instead of re-quantizing).
    pub fn from_image_import(payload: super::image_import::GridImportPayload) -> Self {
        let mut state = Self::from_grid(payload.grid);
        state.dither = payload.dither;
        state.source_image = Some(payload.source);
        state.colors = payload.colors;
        state.filter = payload.filter;
        state.filet = payload.filet;
        state.fill_threshold = payload.fill_threshold;
        state.invert_threshold = payload.invert_threshold;
        state
    }

    fn rebuild_texture_if_needed(&mut self, ctx: &egui::Context) {
        if self.texture.is_some() && !self.texture_dirty {
            return;
        }
        let mut pixels = Vec::with_capacity(self.grid.width * self.grid.height);
        for y in 0..self.grid.height {
            for x in 0..self.grid.width {
                let [r, g, b] = self.grid.get(x, y);
                pixels.push(Color32::from_rgb(r, g, b));
            }
        }
        let image = ColorImage {
            size: [self.grid.width, self.grid.height],
            pixels,
        };
        self.texture =
            Some(ctx.load_texture("colorwork_paint_grid", image, TextureOptions::NEAREST));
        self.texture_dirty = false;
    }

    /// Written color-count instructions for this chart (C2C diagonals or
    /// rows), or `None` for a filet chart, which has its own block/space
    /// instructions.
    pub fn written_instructions(&self) -> Option<String> {
        if self.filet.is_some() {
            return None;
        }
        Some(match self.style {
            WorkStyle::C2c => abyssal_thread_export::write_c2c(&self.grid, self.c2c_start),
            WorkStyle::Rows => {
                abyssal_thread_export::write_row_counts(&self.grid, self.row_options)
            }
        })
    }

    /// `written_instructions`, reusing the last result while nothing it
    /// depends on has changed.
    fn written_instructions_cached(&mut self) -> Option<String> {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (self.grid.width, self.grid.height, &self.grid.cells).hash(&mut h);
        (
            self.style,
            self.c2c_start,
            self.row_options,
            self.filet.is_some(),
        )
            .hash(&mut h);
        let key = h.finish();
        if let Some((k, text)) = &self.written_cache {
            if *k == key {
                return Some(text.clone());
            }
        }
        let text = self.written_instructions()?;
        self.written_cache = Some((key, text.clone()));
        Some(text)
    }

    /// "C2C row 5, tile 2 of 5" / "Row 3, stitch 7" for the cell under
    /// the pointer, in the same numbering the written instructions use.
    fn position_note(&self, (x, y): (usize, usize)) -> String {
        let (w, h) = (self.grid.width, self.grid.height);
        match self.style {
            WorkStyle::C2c => {
                let (row, k) = abyssal_thread_export::c2c_position(w, h, self.c2c_start, (x, y));
                let len = abyssal_thread_export::c2c_row(w, h, self.c2c_start, row).len();
                // Even-numbered rows are read downward, so count from the
                // other end.
                let k = if row % 2 == 1 { len - 1 - k } else { k };
                format!("C2C row {}, tile {} of {len}", row + 1, k + 1)
            }
            WorkStyle::Rows => {
                let o = self.row_options;
                let n = if o.from_bottom { h - 1 - y } else { y };
                let from_right = if o.flat && n % 2 == 1 {
                    !o.first_from_right
                } else {
                    o.first_from_right
                };
                let stitch = if from_right { w - x } else { x + 1 };
                format!("Row {}, stitch {stitch}", n + 1)
            }
        }
    }

    /// Forces the cached texture to be rebuilt next frame. Call this after
    /// replacing `grid`'s contents from outside `show` (e.g. when a DSL
    /// recompile updates the grid in place - see `GoblinApp::recompile_from_dsl`).
    pub fn mark_texture_dirty(&mut self) {
        self.texture_dirty = true;
    }

    /// Re-reads `pending_width`/`pending_height` from the current
    /// `grid` dimensions. Call this after `grid` changes from outside
    /// `resize_canvas` (e.g. `GoblinApp::recompile_from_dsl` replacing
    /// `grid` wholesale) so the size controls don't show stale numbers.
    pub fn sync_pending_from_grid(&mut self) {
        self.pending_width = self.grid.width as u32;
        self.pending_height = self.grid.height as u32;
    }

    fn sts_per_in(&self) -> f32 {
        (self.gauge_sts_per_4in / 4.0).max(0.01)
    }

    fn rows_per_in(&self) -> f32 {
        (self.gauge_rows_per_4in / 4.0).max(0.01)
    }

    fn apply_gauge_size(&mut self) {
        self.pending_width = ((self.desired_width_in * self.sts_per_in()).round() as u32).max(1);
        self.pending_height = ((self.desired_height_in * self.rows_per_in()).round() as u32).max(1);
    }

    fn sync_inches_from_stitches(&mut self) {
        self.desired_width_in = self.pending_width as f32 / self.sts_per_in();
        self.desired_height_in = self.pending_height as f32 / self.rows_per_in();
    }

    /// Resizes the live canvas to `new_width` x `new_height`.
    ///
    /// When this pattern came from Image Import (`source_image` is
    /// `Some`), re-renders straight from the original photo at the new
    /// size/color count - the exact same resize+quantize pipeline Image
    /// Import itself uses. This is the fix for a real bug: adjusting size
    /// here used to just crop/pad the already-quantized grid, leaving the
    /// old content pinned in the top-left corner with blank space around
    /// it instead of actually rescaling the picture.
    ///
    /// For a hand-painted/blank-started canvas (`source_image` is `None`),
    /// there's no source to re-render from, so this falls back to
    /// crop/pad anchored top-left: existing painted cells within the
    /// overlapping region are kept, new area is filled white, and area
    /// outside the new bounds is cropped away.
    /// Sets every cell in the canvas to `color` - the "splash"/background-
    /// fill request: paint the whole background in one click instead of
    /// clicking every cell individually.
    /// Selects `color` (the eyedropper), adding it to the palette if it
    /// isn't there yet - except on a filet chart, whose two colors are
    /// fixed. Returns whether a color was selected.
    fn pick_color(&mut self, color: [u8; 3]) -> bool {
        match self.palette.iter().position(|&c| c == color) {
            Some(i) => self.selected = i,
            None if self.filet.is_none() => {
                self.palette.push(color);
                self.selected = self.palette.len() - 1;
            }
            None => return false,
        }
        true
    }

    /// Recolors every cell of color `from` to `to`. Returns whether any
    /// cell changed.
    fn replace_color(&mut self, from: [u8; 3], to: [u8; 3]) -> bool {
        let mut changed = false;
        for cell in self
            .grid
            .cells
            .iter_mut()
            .filter(|c| **c == from && from != to)
        {
            *cell = to;
            changed = true;
        }
        if changed {
            self.texture_dirty = true;
        }
        changed
    }

    /// The cells a paint action at `(x, y)` touches: itself plus its
    /// reflections across whichever center lines mirroring is on for.
    fn mirrored_cells(&self, x: usize, y: usize) -> Vec<(usize, usize)> {
        let (w, h) = (self.grid.width, self.grid.height);
        let mut cells = vec![(x, y)];
        if self.mirror_x {
            cells.push((w - 1 - x, y));
        }
        if self.mirror_y {
            cells.push((x, h - 1 - y));
        }
        if self.mirror_x && self.mirror_y {
            cells.push((w - 1 - x, h - 1 - y));
        }
        cells.sort_unstable();
        cells.dedup();
        cells
    }

    /// Paints (or bucket-fills) at `(x, y)` with the selected color, plus
    /// the mirrored cells. Returns whether the grid changed.
    fn paint_at(&mut self, x: usize, y: usize) -> bool {
        let color = self.palette[self.selected];
        let mut changed = false;
        for (cx, cy) in self.mirrored_cells(x, y) {
            if self.grid.get(cx, cy) == color {
                continue;
            }
            match self.paint_mode {
                PaintMode::Pixel => {
                    self.grid.set(cx, cy, color);
                    self.texture_dirty = true;
                }
                PaintMode::Bucket => self.flood_fill(cx, cy, color),
                PaintMode::Pick | PaintMode::Select | PaintMode::Shape(_) => continue,
            }
            changed = true;
        }
        changed
    }

    /// The background: the grid's most-used color (ties go to whichever
    /// comes first in the grid). Cut and Delete leave this behind, since a
    /// crochet cell always holds some color.
    fn background(&self) -> [u8; 3] {
        let mut counts: Vec<([u8; 3], usize)> = Vec::new();
        for &c in &self.grid.cells {
            match counts.iter_mut().find(|(k, _)| *k == c) {
                Some((_, n)) => *n += 1,
                None => counts.push((c, 1)),
            }
        }
        let best = counts.iter().map(|&(_, n)| n).max().unwrap_or(0);
        counts
            .into_iter()
            .find(|&(_, n)| n == best)
            .map_or([255, 255, 255], |(c, _)| c)
    }

    /// Stamps `clip` with its top-left cell at `(x, y)`; whatever falls
    /// off the grid is dropped. New colors join the palette - or, on a
    /// filet chart, become whichever of block/space they're closer to.
    /// Returns whether any cell changed.
    fn paste(&mut self, clip: &GridClip, x: usize, y: usize) -> bool {
        let filet = self.filet;
        let fit = |c: [u8; 3]| match filet {
            Some(f) if c != f.block && c != f.space => {
                let d = |a: [u8; 3]| {
                    a.iter()
                        .zip(c)
                        .map(|(&p, q)| (p as i32 - q as i32).pow(2))
                        .sum::<i32>()
                };
                if d(f.block) <= d(f.space) {
                    f.block
                } else {
                    f.space
                }
            }
            _ => c,
        };
        let mut changed = false;
        for cy in 0..clip.height {
            for cx in 0..clip.width {
                let (tx, ty) = (x + cx, y + cy);
                if tx >= self.grid.width || ty >= self.grid.height {
                    continue;
                }
                let Some(c) = clip.cells[cy * clip.width + cx].map(fit) else {
                    continue;
                };
                if self.grid.get(tx, ty) != c {
                    self.grid.set(tx, ty, c);
                    changed = true;
                }
                if !self.palette.contains(&c) {
                    self.palette.push(c);
                }
            }
        }
        if changed {
            self.texture_dirty = true;
        }
        changed
    }

    /// Which selection/clipboard commands are available right now.
    pub fn edit_state(&self) -> EditState {
        EditState {
            has_selection: self.selection.is_some(),
            pasting: self.pasting.is_some(),
            can_paste: clipboard().is_some(),
        }
    }

    /// Runs a selection/clipboard command (from the editor or the Edit
    /// menu). Returns whether the grid changed.
    pub fn run_edit(&mut self, cmd: EditCommand) -> bool {
        let selection = self.selection.map(|r| clamp(&self.grid, r));
        match cmd {
            EditCommand::SelectAll => {
                self.paint_mode = PaintMode::Select;
                self.pasting = None;
                self.selection = Some(Region {
                    x: 0,
                    y: 0,
                    width: self.grid.width,
                    height: self.grid.height,
                });
                false
            }
            EditCommand::Deselect => {
                self.selection = None;
                self.pasting = None;
                self.sel_anchor = None;
                false
            }
            EditCommand::Copy | EditCommand::Cut | EditCommand::Delete => {
                let Some(r) = selection else { return false };
                if cmd != EditCommand::Delete {
                    set_clipboard(GridClip::copy(&self.grid, r));
                    self.edit_note = format!("Copied {} x {}.", r.width, r.height);
                }
                if cmd == EditCommand::Copy {
                    return false;
                }
                let bg = self.background();
                let blank = GridClip {
                    width: r.width,
                    height: r.height,
                    cells: vec![Some(bg); r.width * r.height],
                };
                self.paste(&blank, r.x, r.y)
            }
            EditCommand::Paste => {
                match clipboard() {
                    Some(clip) => {
                        self.paint_mode = PaintMode::Select;
                        self.selection = None;
                        self.pasting = Some(clip);
                        self.edit_note =
                            "Click to place. Shift+click places another; right-click or Esc stops."
                                .to_string();
                    }
                    None => self.edit_note = "Nothing copied yet.".to_string(),
                }
                false
            }
            EditCommand::FlipHorizontal | EditCommand::FlipVertical | EditCommand::Rotate => {
                let turn = |c: &GridClip| match cmd {
                    EditCommand::FlipHorizontal => c.flipped_horizontally(),
                    EditCommand::FlipVertical => c.flipped_vertically(),
                    _ => c.rotated_clockwise(),
                };
                if let Some(clip) = &self.pasting {
                    self.pasting = Some(turn(clip));
                    return false;
                }
                let Some(r) = selection else { return false };
                let clip = turn(&GridClip::copy(&self.grid, r));
                // A rotated non-square selection uncovers part of the old
                // rectangle: that part gets the background.
                let bg = self.background();
                let mut changed = self.paste(
                    &GridClip {
                        width: r.width,
                        height: r.height,
                        cells: vec![Some(bg); r.width * r.height],
                    },
                    r.x,
                    r.y,
                );
                changed |= self.paste(&clip, r.x, r.y);
                self.selection = Some(clamp(
                    &self.grid,
                    Region {
                        x: r.x,
                        y: r.y,
                        width: clip.width,
                        height: clip.height,
                    },
                ));
                changed
            }
        }
    }

    /// Pointer handling for Select mode: drag out a rectangle, or place
    /// the piece being pasted. Returns whether the grid changed.
    fn select_input(&mut self, cell: (usize, usize), input: &SelectInput) -> bool {
        if let Some(clip) = self.pasting.clone() {
            if input.secondary_clicked {
                self.pasting = None;
                return false;
            }
            if !input.clicked {
                return false;
            }
            let changed = self.paste(&clip, cell.0, cell.1);
            self.selection = Some(clamp(
                &self.grid,
                Region {
                    x: cell.0,
                    y: cell.1,
                    width: clip.width,
                    height: clip.height,
                },
            ));
            if !input.shift {
                self.pasting = None;
                self.edit_note.clear();
            }
            return changed;
        }
        if input.secondary_clicked {
            self.selection = None;
            return false;
        }
        if input.pressed {
            self.sel_anchor = Some(cell);
        }
        if let (Some(anchor), true) = (self.sel_anchor, input.down) {
            self.selection = Some(Region::spanning(anchor, cell));
        }
        if input.released {
            self.sel_anchor = None;
        }
        false
    }

    /// The cells a shape dragged from `a` to `b` covers, plus mirror
    /// images, clipped to the grid.
    fn shape_cells(
        &self,
        shape: Shape,
        a: (usize, usize),
        b: (usize, usize),
        constrain: bool,
    ) -> Vec<(usize, usize)> {
        let (w, h) = (self.grid.width, self.grid.height);
        let mut cells = Vec::new();
        for (x, y) in
            abyssal_thread_crossstitch::shape_cells(shape, a, b, self.shape_filled, constrain)
        {
            if x < w && y < h {
                cells.extend(self.mirrored_cells(x, y));
            }
        }
        cells.sort_unstable();
        cells.dedup();
        cells
    }

    /// Paints a shape in the selected color. Returns whether the grid
    /// changed.
    fn draw_shape(
        &mut self,
        shape: Shape,
        a: (usize, usize),
        b: (usize, usize),
        constrain: bool,
    ) -> bool {
        let color = self.palette[self.selected];
        let mut changed = false;
        for (x, y) in self.shape_cells(shape, a, b, constrain) {
            if self.grid.get(x, y) != color {
                self.grid.set(x, y, color);
                changed = true;
            }
        }
        if changed {
            self.texture_dirty = true;
        }
        changed
    }

    /// Turns a Text tool result into a piece to place in the selected
    /// color, following the pointer like a paste.
    fn start_text_paste(&mut self, mask: &super::text_stamp::Mask) {
        let color = self.palette[self.selected];
        self.pasting = Some(GridClip {
            width: mask.width,
            height: mask.height,
            cells: mask.cells.iter().map(|&on| on.then_some(color)).collect(),
        });
        self.paint_mode = PaintMode::Select;
        self.selection = None;
        self.shape_anchor = None;
        self.edit_note =
            "Click where the text's top-left corner goes. Shift+click places it again; right-click or Esc stops."
                .to_string();
    }

    fn fill_all(&mut self, color: [u8; 3]) {
        for cell in self.grid.cells.iter_mut() {
            *cell = color;
        }
        self.texture_dirty = true;
    }

    /// Classic paint-bucket: flood-fills the contiguous region of cells
    /// matching the color at `(start_x, start_y)` with `new_color`, using
    /// 4-connectivity (up/down/left/right, not diagonals - the standard
    /// choice for pixel-art bucket tools). No-ops if the target color
    /// already matches (avoids an infinite/wasted fill).
    fn flood_fill(&mut self, start_x: usize, start_y: usize, new_color: [u8; 3]) {
        let target = self.grid.get(start_x, start_y);
        if target == new_color {
            return;
        }
        let (w, h) = (self.grid.width, self.grid.height);
        let mut stack = vec![(start_x, start_y)];
        while let Some((x, y)) = stack.pop() {
            if self.grid.get(x, y) != target {
                continue;
            }
            self.grid.set(x, y, new_color);
            if x + 1 < w {
                stack.push((x + 1, y));
            }
            if x > 0 {
                stack.push((x - 1, y));
            }
            if y + 1 < h {
                stack.push((x, y + 1));
            }
            if y > 0 {
                stack.push((x, y - 1));
            }
        }
        self.texture_dirty = true;
    }

    fn resize_canvas(&mut self, new_width: usize, new_height: usize) {
        let new_width = new_width.max(1);
        let new_height = new_height.max(1);

        if let Some(source) = &self.source_image {
            let resized = abyssal_thread_imageimport::resize_exact(
                source,
                new_width as u32,
                new_height as u32,
                self.filter,
            );
            self.grid = match self.filet {
                Some(colors) => abyssal_thread_imageimport::threshold(
                    &resized,
                    self.fill_threshold,
                    self.invert_threshold,
                    colors.block,
                    colors.space,
                ),
                None => abyssal_thread_imageimport::quantize_dithered(
                    &resized,
                    self.colors,
                    self.dither,
                ),
            };
            // Refresh the palette to match what's actually achievable at
            // the new size/color count - safe to do here (unlike on every
            // paint stroke, which was the earlier "selected color resets"
            // bug) since this only runs on an explicit size/color change.
            self.palette = self.grid.palette();
            if self.palette.is_empty() {
                self.palette.push([255, 255, 255]);
            }
            self.selected = self.selected.min(self.palette.len() - 1);
            self.texture_dirty = true;
            return;
        }

        if new_width == self.grid.width && new_height == self.grid.height {
            return;
        }
        let mut new_grid = ColorGrid::new(new_width, new_height, [255, 255, 255]);
        let copy_w = new_width.min(self.grid.width);
        let copy_h = new_height.min(self.grid.height);
        for y in 0..copy_h {
            for x in 0..copy_w {
                new_grid.set(x, y, self.grid.get(x, y));
            }
        }
        self.grid = new_grid;
        self.texture_dirty = true;
    }
}

/// "Worked as" choice plus the written color-count instructions, with
/// their reading options, a copyable preview and an export button.
/// Returns whether the work style changed (the pattern text must follow).
fn show_written_panel(ui: &mut egui::Ui, state: &mut ColorworkGridState) -> bool {
    let mut style_changed = false;
    ui.horizontal(|ui| {
        ui.label("Worked as:");
        style_changed |= ui
            .radio_value(&mut state.style, WorkStyle::Rows, "Rows")
            .on_hover_text("Graphgan / tapestry: one square is one stitch, worked row by row.")
            .changed();
        style_changed |= ui
            .radio_value(&mut state.style, WorkStyle::C2c, "Corner to corner (C2C)")
            .on_hover_text(
                "One square is one tile (ch 3 + 3 dc), worked in diagonal rows from a \
                 bottom corner. Saved with the pattern.",
            )
            .changed();
    });
    egui::CollapsingHeader::new("Written instructions")
        .id_salt("colorwork_written_instructions")
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| match state.style {
                WorkStyle::C2c => {
                    ui.label("Start at the bottom:");
                    ui.radio_value(&mut state.c2c_start, C2cStart::BottomRight, "right corner");
                    ui.radio_value(&mut state.c2c_start, C2cStart::BottomLeft, "left corner");
                }
                WorkStyle::Rows => {
                    let o = &mut state.row_options;
                    ui.label("Row 1 is the");
                    ui.radio_value(&mut o.from_bottom, true, "bottom");
                    ui.radio_value(&mut o.from_bottom, false, "top");
                    ui.label("row, read from the");
                    ui.radio_value(&mut o.first_from_right, true, "right");
                    ui.radio_value(&mut o.first_from_right, false, "left");
                    ui.separator();
                    ui.radio_value(&mut o.flat, true, "Flat (turn each row)");
                    ui.radio_value(&mut o.flat, false, "In the round");
                }
            });
            let Some(mut text) = state.written_instructions_cached() else {
                return;
            };
            egui::ScrollArea::vertical()
                .id_salt("colorwork_written_scroll")
                .max_height(180.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut text)
                            .desired_width(f32::INFINITY)
                            .font(egui::TextStyle::Monospace)
                            .interactive(false),
                    );
                });
            ui.horizontal(|ui| {
                if ui.button("Copy").clicked() {
                    ui.ctx().copy_text(text.clone());
                }
                if ui.button("Export written instructions...").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Text", &["txt"])
                        .set_file_name("instructions.txt")
                        .save_file()
                    {
                        let _ = std::fs::write(&path, &text);
                    }
                }
                ui.weak("Also included in the PDF and in Export legend.");
            });
        });
    style_changed
}

/// Foundation chain count + written block/space row instructions for a
/// filet mesh chart, with a read-only (but selectable/copyable) preview
/// and a save-to-file button - the same "Export ...txt" pattern the
/// colorwork legend export already uses elsewhere in this app.
fn show_filet_panel(ui: &mut egui::Ui, colors: FiletColors, grid: &ColorGrid) {
    ui.separator();
    ui.heading("Filet pattern");
    let chain = abyssal_thread_export::filet_starting_chain(grid.width);
    let terms = super::locale::terms();
    ui.label(format!(
        "Foundation chain: {chain} {}",
        abyssal_thread_export::filet_turning_chain_note(terms)
    ));
    let mut instructions =
        abyssal_thread_export::write_filet_instructions_in(grid, colors.block, terms);
    ui.label("Written instructions:");
    egui::ScrollArea::vertical()
        .id_salt("filet_instructions_scroll")
        .max_height(160.0)
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::multiline(&mut instructions)
                    .desired_width(f32::INFINITY)
                    .font(egui::TextStyle::Monospace)
                    .interactive(false),
            );
        });
    if ui.button("Export written instructions...").clicked() {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Text", &["txt"])
            .set_file_name("filet_instructions.txt")
            .save_file()
        {
            let _ = std::fs::write(&path, &instructions);
        }
    }
}

/// Renders the palette + paint grid. Returns `true` if any cell's color
/// changed this frame - the caller should re-derive the `StitchGraph`/DSL
/// text from `state.grid` when it does (see `GoblinApp::sync_dsl_from_colorwork`).
/// `recent` is the app-wide recently-used-colors strip shared with the
/// shaped-pattern grid editor's per-stitch color picker (see
/// `recent_colors` module doc) - colors added to this palette get recorded
/// there too, and clicking a recent swatch here quick-adds/-selects it.
pub fn show(
    ui: &mut egui::Ui,
    state: &mut ColorworkGridState,
    recent: &mut crate::gui::recent_colors::RecentColors,
) -> bool {
    let mut modified = false;

    ui.heading("Canvas size");
    let mut gauge_changed = false;
    ui.horizontal(|ui| {
        ui.label("Set size by:");
        ui.radio_value(&mut state.size_mode, SizeMode::Stitches, "Stitch count");
        if ui
            .radio_value(
                &mut state.size_mode,
                SizeMode::Inches,
                format!("Finished size ({})", super::locale::length_unit()),
            )
            .clicked()
        {
            state.sync_inches_from_stitches();
        }
    });
    ui.horizontal(|ui| {
        ui.label("Gauge:");
        gauge_changed |= super::locale::gauge_value(ui, &mut state.gauge_sts_per_4in).changed();
        ui.label("sts,");
        gauge_changed |= super::locale::gauge_value(ui, &mut state.gauge_rows_per_4in).changed();
        ui.label(format!("rows, {}", super::locale::gauge_span()));
    });

    let mut dims_changed = false;
    match state.size_mode {
        SizeMode::Stitches => {
            ui.horizontal(|ui| {
                ui.label(if state.style == WorkStyle::C2c {
                    "Width (tiles):"
                } else {
                    "Width (stitches):"
                });
                dims_changed |= ui
                    .add(egui::Slider::new(&mut state.pending_width, 1..=400))
                    .changed();
                dims_changed |= ui
                    .add(egui::DragValue::new(&mut state.pending_width))
                    .changed();
            });
            ui.horizontal(|ui| {
                ui.label(if state.style == WorkStyle::C2c {
                    "Height (tiles):"
                } else {
                    "Height (rows):"
                });
                dims_changed |= ui
                    .add(egui::Slider::new(&mut state.pending_height, 1..=400))
                    .changed();
                dims_changed |= ui
                    .add(egui::DragValue::new(&mut state.pending_height))
                    .changed();
            });
        }
        SizeMode::Inches => {
            let mut inches_changed = false;
            ui.horizontal(|ui| {
                ui.label(format!("Width ({}):", super::locale::length_unit()));
                inches_changed |=
                    super::locale::length_value(ui, &mut state.desired_width_in, 0.5..=200.0)
                        .changed();
            });
            ui.horizontal(|ui| {
                ui.label(format!("Height ({}):", super::locale::length_unit()));
                inches_changed |=
                    super::locale::length_value(ui, &mut state.desired_height_in, 0.5..=200.0)
                        .changed();
            });
            if inches_changed || gauge_changed {
                state.apply_gauge_size();
                dims_changed = true;
            }
        }
    }

    if dims_changed {
        let (w, h) = (state.pending_width as usize, state.pending_height as usize);
        state.resize_canvas(w, h);
        state.sync_pending_from_grid();
        modified = true;
    }

    let mut colors_changed = false;
    if state.source_image.is_some() {
        if state.filet.is_some() {
            ui.horizontal(|ui| {
                ui.label("Fill threshold:");
                colors_changed |= ui
                    .add(egui::Slider::new(&mut state.fill_threshold, 0..=255))
                    .changed();
                colors_changed |= ui.checkbox(&mut state.invert_threshold, "Invert").changed();
            });
        } else {
            ui.horizontal(|ui| {
                ui.label("Colors:");
                colors_changed |= ui
                    .add(egui::Slider::new(&mut state.colors, 1..=16))
                    .changed();
            });
            colors_changed |= super::crossstitch_grid::dither_ui(ui, &mut state.dither);
        }
        if colors_changed {
            let (w, h) = (state.pending_width as usize, state.pending_height as usize);
            state.resize_canvas(w, h);
            modified = true;
        }
    }

    let est_w_in = state.grid.width as f32 / state.sts_per_in();
    let est_h_in = state.grid.height as f32 / state.rows_per_in();
    let unit = if state.filet.is_some() {
        "Block count"
    } else if state.style == WorkStyle::C2c {
        "Tile count"
    } else {
        "Stitch count"
    };
    ui.label(format!(
        "{unit}: {} ({} x {}) \u{2192} approx finished size at this gauge: {}",
        state.grid.width * state.grid.height,
        state.grid.width,
        state.grid.height,
        super::locale::size(est_w_in, est_h_in),
    ));

    if let Some(colors) = state.filet {
        show_filet_panel(ui, colors, &state.grid);
    } else {
        ui.separator();
        modified |= show_written_panel(ui, state);
    }

    ui.separator();
    ui.horizontal(|ui| {
        ui.label("Palette:");
        let mut to_remove = None;
        let mut replace = None;
        for (i, &[r, g, b]) in state.palette.clone().iter().enumerate() {
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
            ui.painter()
                .rect_filled(rect, 2.0, Color32::from_rgb(r, g, b));
            let stroke = if i == state.selected {
                egui::Stroke::new(2.0_f32, Color32::WHITE)
            } else {
                egui::Stroke::new(1.0_f32, Color32::from_gray(90))
            };
            ui.painter().rect_stroke(rect, 2.0, stroke);
            super::a11y::rgb_swatch(&response, [r, g, b], i == state.selected);
            if response.clicked() {
                state.selected = i;
            }
            // A filet chart's palette is locked to exactly its two colors -
            // block/space semantics assume there are no others.
            if state.filet.is_none() {
                let selected = state.selected;
                response.context_menu(|ui| {
                    if i != selected {
                        if ui
                            .button("Replace on the grid with the selected color")
                            .clicked()
                        {
                            replace = Some((i, false));
                            ui.close_menu();
                        }
                        if ui
                            .button("Merge into the selected color")
                            .on_hover_text("Replace on the grid, then remove this swatch.")
                            .clicked()
                        {
                            replace = Some((i, true));
                            ui.close_menu();
                        }
                    } else {
                        ui.weak("To replace this color, select another one first.");
                    }
                    // Must always keep at least one color to paint with.
                    if ui
                        .add_enabled(
                            state.palette.len() > 1,
                            egui::Button::new("Remove from palette"),
                        )
                        .on_hover_text("The grid keeps its colors; only the swatch goes.")
                        .clicked()
                    {
                        to_remove = Some(i);
                        ui.close_menu();
                    }
                });
            }
        }
        if let Some((i, merge)) = replace {
            let (from, to) = (state.palette[i], state.palette[state.selected]);
            modified |= state.replace_color(from, to);
            if merge {
                to_remove = Some(i);
            }
        }
        if let Some(i) = to_remove {
            state.palette.remove(i);
            if state.selected >= state.palette.len() {
                state.selected = state.palette.len() - 1;
            } else if state.selected > i {
                state.selected -= 1;
            }
        }

        if state.filet.is_none() {
            ui.separator();
            egui::color_picker::color_edit_button_srgb(ui, &mut state.new_color);
            if ui.button("+ Add color").clicked() {
                state.palette.push(state.new_color);
                state.selected = state.palette.len() - 1;
                recent.record(state.new_color);
            }
        }
    });
    if state.filet.is_some() {
        ui.small("Select Block or Space, then click (or click-and-drag) a square to set it.");
    } else {
        ui.small("Left-click a swatch to select it, right-click to replace or remove it.");
        if let Some(picked) = recent.show(ui) {
            // Quick-add/-select rather than blindly pushing a duplicate -
            // reusing a color someone already picked here or in the shaped
            // grid editor should feel like picking it, not cluttering the
            // palette with two swatches of the same color.
            match state.palette.iter().position(|&c| c == picked) {
                Some(i) => state.selected = i,
                None => {
                    state.palette.push(picked);
                    state.selected = state.palette.len() - 1;
                }
            }
        }
    }

    ui.horizontal(|ui| {
        if ui
            .button("Fill All")
            .on_hover_text("Fills the whole canvas with the selected color - handy for setting a background before painting a design on top.")
            .clicked()
        {
            let color = state.palette[state.selected];
            state.fill_all(color);
            modified = true;
        }
        ui.separator();
        ui.label("Paint mode:");
        ui.radio_value(&mut state.paint_mode, PaintMode::Pixel, "Pixel");
        ui.radio_value(&mut state.paint_mode, PaintMode::Bucket, "Bucket fill")
            .on_hover_text("Click a cell to flood-fill its whole connected same-color region, like a paint-bucket tool.");
        if ui
            .radio(state.paint_mode == PaintMode::Pick, "Pick color")
            .on_hover_text("Eyedropper: click a cell to select its color, then go back to painting. Alt+click does the same in any mode.")
            .clicked()
            && state.paint_mode != PaintMode::Pick
        {
            state.mode_before_pick = state.paint_mode;
            state.paint_mode = PaintMode::Pick;
        }
        ui.radio_value(&mut state.paint_mode, PaintMode::Select, "Select")
            .on_hover_text("Drag a rectangle, then copy (Ctrl+C), cut (Ctrl+X), delete (Del), flip or rotate it. Ctrl+V pastes. Cut and Delete leave the background color (the most-used one).");
    });
    ui.horizontal(|ui| {
        ui.label("Shapes:");
        let shapes = [
            (Shape::Line, "Line", "Drag a straight line. Hold Shift for horizontal, vertical or 45 degrees. Right-click cancels."),
            (Shape::Rectangle, "Rectangle", "Drag a rectangle. Hold Shift for a square. Right-click cancels."),
            (Shape::Ellipse, "Ellipse", "Drag an ellipse. Hold Shift for a circle. Right-click cancels."),
        ];
        for (shape, label, tip) in shapes {
            if ui
                .radio(state.paint_mode == PaintMode::Shape(shape), label)
                .on_hover_text(tip)
                .clicked()
            {
                state.paint_mode = PaintMode::Shape(shape);
                state.shape_anchor = None;
            }
        }
        if matches!(
            state.paint_mode,
            PaintMode::Shape(Shape::Rectangle | Shape::Ellipse)
        ) {
            ui.checkbox(&mut state.shape_filled, "Filled");
        }
        ui.separator();
        if ui
            .button("Text...")
            .on_hover_text("Type words and place them on the grid in the selected color.")
            .clicked()
        {
            state.text_stamp.open = true;
        }
    });
    let stamp_color = state.palette[state.selected];
    if let Some(mask) = state.text_stamp.show(ui.ctx(), stamp_color) {
        state.start_text_paste(&mask);
    }
    if state.paint_mode != PaintMode::Select {
        state.selection = None;
        state.pasting = None;
    }
    let mut command = edit::from_keyboard(ui.ctx());
    if state.paint_mode == PaintMode::Select {
        let size = state.selection.map(|r| (r.width, r.height));
        if let Some(cmd) = edit::toolbar(ui, state.edit_state(), size, &state.edit_note) {
            command = Some(cmd);
        }
    }
    if let Some(cmd) = command {
        modified |= state.run_edit(cmd);
    }
    ui.horizontal_wrapped(|ui| {
        ui.label("Zoom:");
        ui.add(egui::Slider::new(&mut state.cell_px, MIN_CELL_PX..=MAX_CELL_PX).show_value(false));
        ui.label(format!("{:.0}%", state.cell_px / DEFAULT_CELL_PX * 100.0));
        if ui
            .button("Fit")
            .on_hover_text("Zoom to show the whole grid")
            .clicked()
        {
            let (w, h) = (state.grid.width as f32, state.grid.height as f32);
            if state.view_size.x > 0.0 && w > 0.0 && h > 0.0 {
                state.cell_px = (state.view_size.x / w)
                    .min(state.view_size.y / h)
                    .clamp(MIN_CELL_PX, MAX_CELL_PX);
                state.scroll_to = Some(egui::Vec2::ZERO);
            }
        }
        if ui.button("100%").clicked() {
            state.cell_px = DEFAULT_CELL_PX;
        }
        ui.separator();
        let tip = "Everything you paint is repeated on the other side of the grid's center line.";
        ui.checkbox(&mut state.mirror_x, "Mirror left/right")
            .on_hover_text(tip);
        ui.checkbox(&mut state.mirror_y, "Mirror top/bottom")
            .on_hover_text(tip);
    });

    ui.separator();
    ui.label("Click, or click-and-drag, to paint. Ctrl+scroll zooms; middle-drag or Space+drag moves around; Alt+click picks up a color.");

    state.rebuild_texture_if_needed(ui.ctx());
    let Some(texture) = state.texture.clone() else {
        return modified;
    };

    let cell = state.cell_px;
    let display_size = egui::vec2(
        state.grid.width as f32 * cell,
        state.grid.height as f32 * cell,
    );

    let mut area = egui::ScrollArea::both();
    if let Some(offset) = state.scroll_to.take() {
        area = area.scroll_offset(offset);
    }
    let scroll = area.show(ui, |ui| {
        let (rect, response) = ui.allocate_exact_size(display_size, egui::Sense::click_and_drag());
        super::a11y::canvas(
            &response,
            format!(
                "Colorwork grid, {} stitches wide by {} rows. Click or drag to paint with the selected color.",
                state.grid.width, state.grid.height
            ),
        );
        ui.painter().image(
            texture.id(),
            rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );

        // Cell-boundary overlay, drawn as plain line segments rather than
        // per-cell widgets - only for the visible part, and only when
        // cells are big enough for lines to help rather than smear.
        let visible = ui.clip_rect().intersect(rect);
        if cell >= 5.0 {
            let line_stroke = egui::Stroke::new(1.0_f32, Color32::from_black_alpha(60));
            let col0 = ((visible.min.x - rect.min.x) / cell).floor().max(0.0) as usize;
            let col1 =
                (((visible.max.x - rect.min.x) / cell).ceil() as usize).min(state.grid.width);
            let row0 = ((visible.min.y - rect.min.y) / cell).floor().max(0.0) as usize;
            let row1 =
                (((visible.max.y - rect.min.y) / cell).ceil() as usize).min(state.grid.height);
            for col in col0..=col1 {
                let x = rect.min.x + col as f32 * cell;
                ui.painter().line_segment(
                    [egui::pos2(x, visible.min.y), egui::pos2(x, visible.max.y)],
                    line_stroke,
                );
            }
            for row in row0..=row1 {
                let y = rect.min.y + row as f32 * cell;
                ui.painter().line_segment(
                    [egui::pos2(visible.min.x, y), egui::pos2(visible.max.x, y)],
                    line_stroke,
                );
            }
        }
        let axis = egui::Stroke::new(2.0_f32, Color32::from_rgba_unmultiplied(90, 200, 255, 200));
        if state.mirror_x {
            let x = rect.center().x;
            ui.painter()
                .line_segment([egui::pos2(x, rect.min.y), egui::pos2(x, rect.max.y)], axis);
        }
        if state.mirror_y {
            let y = rect.center().y;
            ui.painter()
                .line_segment([egui::pos2(rect.min.x, y), egui::pos2(rect.max.x, y)], axis);
        }

        if let (Some(r), true) = (state.selection, state.pasting.is_none()) {
            let sel = egui::Rect::from_min_max(
                rect.min + egui::vec2(r.x as f32 * cell, r.y as f32 * cell),
                rect.min
                    + egui::vec2(
                        (r.x + r.width) as f32 * cell,
                        (r.y + r.height) as f32 * cell,
                    ),
            );
            ui.painter()
                .rect_filled(sel, 0.0, Color32::from_rgba_unmultiplied(90, 200, 255, 30));
            ui.painter()
                .rect_stroke(sel, 0.0, egui::Stroke::new(3.0_f32, Color32::BLACK));
            ui.painter().rect_stroke(
                sel,
                0.0,
                egui::Stroke::new(1.5_f32, Color32::from_rgb(90, 200, 255)),
            );
        }

        // Navigation: Ctrl+scroll zooms around the pointer; middle-drag
        // or Space+drag pans. Applied next frame through `scroll_to`.
        let viewport = ui.clip_rect();
        let offset = viewport.min - rect.min;
        let typing = ui.ctx().wants_keyboard_input();
        let (zoom, pan_delta, panning, alt) = ui.input(|i| {
            let space = !typing && i.key_down(egui::Key::Space);
            let panning = i.pointer.middle_down() || (space && i.pointer.primary_down());
            (i.zoom_delta(), i.pointer.delta(), panning, i.modifiers.alt)
        });
        if response.hovered() && zoom != 1.0 {
            if let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
                let old = state.cell_px;
                state.cell_px = (old * zoom).clamp(MIN_CELL_PX, MAX_CELL_PX);
                let k = state.cell_px / old;
                let content = pos - rect.min;
                state.scroll_to = Some((content * k - (pos - viewport.min)).max(egui::Vec2::ZERO));
            }
        }
        if panning && (response.hovered() || response.dragged()) {
            state.scroll_to = Some((offset - pan_delta).max(egui::Vec2::ZERO));
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            return;
        }

        // `hover_pos()` (rather than `interact_pointer_pos()`) so this
        // doesn't depend on exactly when egui considers a widget
        // "interacted with" - just: where is the pointer right now, is it
        // inside our rect, which cell does that map to.
        let Some(pos) = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|p| rect.contains(*p))
        else {
            if ui.input(|i| i.pointer.primary_released()) {
                state.sel_anchor = None;
                if let (PaintMode::Shape(shape), Some(anchor)) =
                    (state.paint_mode, state.shape_anchor.take())
                {
                    let shift = ui.input(|i| i.modifiers.shift);
                    modified |= state.draw_shape(shape, anchor, state.shape_end, shift);
                }
            }
            return;
        };
        let local = pos - rect.min;
        let (cx, cy) = (
            ((local.x / cell) as usize).min(state.grid.width - 1),
            ((local.y / cell) as usize).min(state.grid.height - 1),
        );

        // Where the pointer is in working order: the C2C diagonal (or the
        // row) is outlined, with its number beside the pointer.
        if state.filet.is_none() && !(panning || response.dragged()) {
            let guide = egui::Stroke::new(1.5_f32, Color32::from_rgb(255, 170, 40));
            let cell_rect = |x: usize, y: usize| {
                egui::Rect::from_min_size(
                    rect.min + egui::vec2(x as f32 * cell, y as f32 * cell),
                    egui::vec2(cell, cell),
                )
            };
            match state.style {
                WorkStyle::C2c => {
                    let (row, _) = abyssal_thread_export::c2c_position(
                        state.grid.width,
                        state.grid.height,
                        state.c2c_start,
                        (cx, cy),
                    );
                    for (x, y) in abyssal_thread_export::c2c_row(
                        state.grid.width,
                        state.grid.height,
                        state.c2c_start,
                        row,
                    ) {
                        ui.painter()
                            .rect_stroke(cell_rect(x, y).shrink(1.0), 0.0, guide);
                    }
                }
                WorkStyle::Rows => {
                    let row = egui::Rect::from_min_max(
                        cell_rect(0, cy).min,
                        cell_rect(state.grid.width - 1, cy).max,
                    );
                    ui.painter().rect_stroke(row, 0.0, guide);
                }
            }
            let note = state.position_note((cx, cy));
            let galley = ui.painter().layout_no_wrap(
                note,
                egui::FontId::proportional(13.0),
                Color32::WHITE,
            );
            let at = pos + egui::vec2(16.0, 16.0);
            let bg = egui::Rect::from_min_size(at, galley.size()).expand(3.0);
            ui.painter().rect_filled(bg, 3.0, Color32::from_black_alpha(190));
            ui.painter().galley(at, galley, Color32::WHITE);
        }

        // Eyedropper: the Pick mode, or Alt+click in any mode.
        if response.clicked() && (alt || state.paint_mode == PaintMode::Pick) {
            if state.pick_color(state.grid.get(cx, cy)) && state.paint_mode == PaintMode::Pick {
                state.paint_mode = state.mode_before_pick;
            }
            return;
        }

        if state.paint_mode == PaintMode::Select {
            let to_screen =
                |x: usize, y: usize| rect.min + egui::vec2(x as f32 * cell, y as f32 * cell);
            let sel_stroke = egui::Stroke::new(1.5_f32, Color32::from_rgb(90, 200, 255));
            if let Some(clip) = &state.pasting {
                for y in 0..clip.height {
                    for x in 0..clip.width {
                        let Some([r, g, b]) = clip.cells[y * clip.width + x] else {
                            continue;
                        };
                        let min = to_screen(cx + x, cy + y);
                        ui.painter().rect_filled(
                            egui::Rect::from_min_size(min, egui::vec2(cell, cell)),
                            0.0,
                            Color32::from_rgb(r, g, b).gamma_multiply(0.8),
                        );
                    }
                }
                let outline = egui::Rect::from_min_max(
                    to_screen(cx, cy),
                    to_screen(cx + clip.width, cy + clip.height),
                );
                ui.painter().rect_stroke(outline, 0.0, sel_stroke);
            }
            let input = ui.input(|i| SelectInput {
                pressed: response.hovered() && i.pointer.primary_pressed(),
                down: response.hovered() && i.pointer.primary_down(),
                released: i.pointer.primary_released(),
                clicked: response.clicked(),
                secondary_clicked: response.secondary_clicked(),
                shift: i.modifiers.shift,
            });
            if state.select_input((cx, cy), &input) {
                modified = true;
            }
            return;
        }

        if let PaintMode::Shape(shape) = state.paint_mode {
            let (shift, pressed, released) = ui.input(|i| {
                (
                    i.modifiers.shift,
                    response.hovered() && i.pointer.primary_pressed(),
                    i.pointer.primary_released(),
                )
            });
            if response.secondary_clicked() {
                state.shape_anchor = None;
            }
            if pressed && !alt {
                state.shape_anchor = Some((cx, cy));
            }
            state.shape_end = (cx, cy);
            if let Some(anchor) = state.shape_anchor {
                if released {
                    state.shape_anchor = None;
                    modified |= state.draw_shape(shape, anchor, (cx, cy), shift);
                } else {
                    let [r, g, b] = stamp_color;
                    let color = Color32::from_rgb(r, g, b).gamma_multiply(0.8);
                    for (x, y) in state.shape_cells(shape, anchor, (cx, cy), shift) {
                        ui.painter().rect_filled(
                            egui::Rect::from_min_size(
                                rect.min + egui::vec2(x as f32 * cell, y as f32 * cell),
                                egui::vec2(cell, cell),
                            ),
                            0.0,
                            color,
                        );
                    }
                }
            }
            return;
        }

        let pointer_down = ui.input(|i| i.pointer.primary_down());
        // Bucket fill only triggers on a discrete click, never while
        // dragging - continuously re-flood-filling on every drag frame
        // would be surprising (and wasteful) compared to pixel mode's
        // paint-while-dragging behavior.
        let painting = match state.paint_mode {
            PaintMode::Pixel => response.hovered() && (pointer_down || response.clicked()),
            PaintMode::Bucket => response.clicked(),
            PaintMode::Pick | PaintMode::Select | PaintMode::Shape(_) => false,
        };
        if painting && !alt && state.paint_at(cx, cy) {
            modified = true;
        }
    });
    state.view_size = scroll.inner_rect.size();

    modified
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: [u8; 3] = [255, 255, 255];
    const R: [u8; 3] = [200, 0, 0];
    const B: [u8; 3] = [0, 0, 200];

    fn state(w: usize, h: usize) -> ColorworkGridState {
        let mut s = ColorworkGridState::from_grid(ColorGrid::new(w, h, W));
        s.palette = vec![W, R];
        s.selected = 1;
        s
    }

    fn painted(s: &ColorworkGridState) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for y in 0..s.grid.height {
            for x in 0..s.grid.width {
                if s.grid.get(x, y) != W {
                    out.push((x, y));
                }
            }
        }
        out
    }

    #[test]
    fn mirrored_painting_covers_every_enabled_reflection_once() {
        let mut s = state(5, 4);
        assert!(s.paint_at(0, 0));
        assert_eq!(painted(&s), vec![(0, 0)]);
        s.mirror_x = true;
        s.paint_at(1, 1);
        assert_eq!(painted(&s), vec![(0, 0), (1, 1), (3, 1)]);
        s.mirror_y = true;
        s.paint_at(0, 3);
        assert!(painted(&s).contains(&(4, 0)));
        // Center column with left/right mirroring is painted once.
        assert_eq!(s.mirrored_cells(2, 1), vec![(2, 1), (2, 2)]);
    }

    #[test]
    fn mirrored_bucket_fill_fills_each_side() {
        let mut s = state(4, 1);
        s.grid.set(1, 0, B);
        s.grid.set(2, 0, B); // splits the row into (0) and (3)
        s.paint_mode = PaintMode::Bucket;
        s.mirror_x = true;
        assert!(s.paint_at(0, 0));
        assert_eq!(s.grid.get(0, 0), R);
        assert_eq!(s.grid.get(3, 0), R);
        assert_eq!(s.grid.get(1, 0), B);
    }

    #[test]
    fn pick_selects_existing_colors_and_adds_new_ones() {
        let mut s = state(2, 1);
        assert!(s.pick_color(W));
        assert_eq!(s.selected, 0);
        assert!(s.pick_color(B));
        assert_eq!(s.palette.len(), 3);
        assert_eq!(s.selected, 2);
        // A filet chart's two colors are fixed.
        s.filet = Some(FiletColors { block: R, space: W });
        assert!(!s.pick_color([1, 2, 3]));
        assert_eq!(s.palette.len(), 3);
    }

    fn region(x: usize, y: usize, width: usize, height: usize) -> Region {
        Region {
            x,
            y,
            width,
            height,
        }
    }

    /// The whole copy / cut / paste flow in one test, since the clipboard
    /// is shared and tests run in parallel.
    #[test]
    fn select_copy_cut_and_paste_leave_the_background() {
        let mut s = state(4, 3); // all white: white is the background
        s.grid.set(0, 0, R);
        s.grid.set(1, 0, B);
        s.paint_mode = PaintMode::Select;
        let press = SelectInput {
            pressed: true,
            down: true,
            ..Default::default()
        };
        s.select_input((1, 0), &press);
        s.select_input(
            (0, 0),
            &SelectInput {
                down: true,
                ..Default::default()
            },
        );
        s.select_input(
            (0, 0),
            &SelectInput {
                released: true,
                ..Default::default()
            },
        );
        assert_eq!(s.selection, Some(region(0, 0, 2, 1)));

        assert!(s.run_edit(EditCommand::Cut));
        assert_eq!(&s.grid.cells[..2], &[W, W]);
        s.run_edit(EditCommand::Paste);
        let click = SelectInput {
            clicked: true,
            ..Default::default()
        };
        // Hanging off the right edge: what fits is placed, and only colors
        // that actually landed join the palette.
        s.palette = vec![W];
        assert!(s.select_input((3, 2), &click));
        assert_eq!(s.grid.get(3, 2), R);
        assert!(s.pasting.is_none());
        assert_eq!(s.selection, Some(region(3, 2, 1, 1)));
        assert_eq!(s.palette, vec![W, R]);
    }

    #[test]
    fn flip_and_rotate_in_place_refill_uncovered_cells_with_the_background() {
        let mut s = state(3, 3);
        s.grid.set(0, 0, R);
        s.grid.set(1, 0, B);
        s.selection = Some(region(0, 0, 2, 1));
        assert!(s.run_edit(EditCommand::FlipHorizontal));
        assert_eq!((s.grid.get(0, 0), s.grid.get(1, 0)), (B, R));
        assert!(s.run_edit(EditCommand::Rotate));
        assert_eq!(s.selection, Some(region(0, 0, 1, 2)));
        assert_eq!((s.grid.get(0, 0), s.grid.get(0, 1)), (B, R));
        assert_eq!(s.grid.get(1, 0), W, "uncovered cell gets the background");
    }

    #[test]
    fn background_is_the_most_used_color() {
        let mut s = state(3, 1);
        s.grid.cells = vec![R, B, B];
        assert_eq!(s.background(), B);
        s.grid.cells = vec![R, B, W];
        assert_eq!(s.background(), R, "ties go to the first one");
    }

    #[test]
    fn pasting_into_filet_snaps_colors_to_block_or_space() {
        let mut s = state(2, 1);
        s.filet = Some(FiletColors {
            block: [0, 0, 0],
            space: W,
        });
        let clip = GridClip {
            width: 2,
            height: 1,
            cells: vec![Some([30, 30, 30]), Some([220, 220, 220])],
        };
        s.paste(&clip, 0, 0);
        assert_eq!(s.grid.cells, vec![[0, 0, 0], W]);
    }

    #[test]
    fn replace_color_recolors_every_matching_cell() {
        let mut s = state(3, 1);
        s.grid.set(0, 0, B);
        s.grid.set(2, 0, B);
        assert!(s.replace_color(B, R));
        assert_eq!(s.grid.cells, vec![R, W, R]);
        assert!(!s.replace_color(B, R), "nothing left to replace");
        assert!(!s.replace_color(W, W));
    }

    #[test]
    fn hover_position_matches_the_written_numbering() {
        // 3 wide x 2 high, C2C from the bottom right.
        let mut s = state(3, 2);
        s.style = WorkStyle::C2c;
        assert_eq!(s.position_note((2, 1)), "C2C row 1, tile 1 of 1");
        // Row 2 is read downward: the top tile comes first.
        assert_eq!(s.position_note((2, 0)), "C2C row 2, tile 1 of 2");
        assert_eq!(s.position_note((1, 1)), "C2C row 2, tile 2 of 2");
        assert_eq!(s.position_note((0, 0)), "C2C row 4, tile 1 of 1");

        s.style = WorkStyle::Rows;
        // Row 1 = bottom row, read from the right.
        assert_eq!(s.position_note((2, 1)), "Row 1, stitch 1");
        // Row 2 = top row, read from the left.
        assert_eq!(s.position_note((0, 0)), "Row 2, stitch 1");
    }

    #[test]
    fn written_instructions_follow_the_style_and_skip_filet() {
        let mut s = state(3, 2);
        assert!(s
            .written_instructions()
            .unwrap()
            .starts_with("Worked in rows"));
        s.style = WorkStyle::C2c;
        assert!(s
            .written_instructions()
            .unwrap()
            .starts_with("Corner to corner"));
        let cached = s.written_instructions_cached().unwrap();
        assert!(s.paint_at(0, 0));
        assert_ne!(s.written_instructions_cached().unwrap(), cached);
        s.filet = Some(FiletColors { block: R, space: W });
        assert!(s.written_instructions().is_none());
    }

    #[test]
    fn shapes_paint_the_selected_color_with_mirroring() {
        let mut s = state(5, 5);
        s.mirror_y = true;
        assert!(s.draw_shape(Shape::Rectangle, (0, 0), (4, 1), false));
        // Outline rows 0-1 and their mirror, rows 3-4.
        assert_eq!(s.grid.get(2, 0), R);
        assert_eq!(s.grid.get(2, 4), R);
        assert_eq!(s.grid.get(0, 3), R);
        assert_eq!(s.grid.get(2, 2), W, "middle row untouched");
        assert!(!s.draw_shape(Shape::Rectangle, (0, 0), (4, 1), false));
    }

    #[test]
    fn text_paste_only_paints_the_letters() {
        let mut s = state(3, 1);
        s.grid.set(1, 0, B);
        let mask = crate::gui::text_stamp::Mask {
            width: 3,
            height: 1,
            cells: vec![true, false, true],
        };
        s.start_text_paste(&mask);
        let clip = s.pasting.clone().expect("pasting");
        assert!(s.paste(&clip, 0, 0));
        assert_eq!(s.grid.cells, vec![R, B, R]);
    }
}
