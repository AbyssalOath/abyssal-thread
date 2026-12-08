//! Cross-stitch chart editor (the Grid tab when a cross-stitch pattern is
//! loaded) and the Materials tab.
//!
//! Rendering follows `colorwork_grid.rs`'s performance rule - full crosses
//! are one GPU texture plus one interactive region, never a widget per
//! square. Everything else is painted on top each frame, but only for the
//! visible part of the scroll area: symbols (once squares are big enough
//! to read), part stitches, then backstitch lines and knots, so a 200x200
//! chart still costs a few hundred shapes per frame, not 40,000.

use super::edit::{self, EditCommand, EditState};
use super::locale;
use abyssal_thread_core::ColorGrid;
use abyssal_thread_crossstitch::chart::{COMMON_HOOPS_IN, HOOP_MARGIN_IN};
use abyssal_thread_crossstitch::export::{
    contrasting_ink, half_stitch_ends, quarter_origin, split_triangle, usage_summary,
};
use abyssal_thread_crossstitch::threads::find_thread;
use abyssal_thread_crossstitch::{
    Backstitch, BlendThread, Catalog, Chart, Clip, Corner, Diagonal, Fabric, Floss, GridCraft,
    Knot, Partial, Progress, Region, Shape,
};
use abyssal_thread_imageimport::{quantize_dithered, resize_exact, Dither, ResizeFilter};
use eframe::egui::{self, Color32, ColorImage, TextureHandle, TextureOptions};
use image::DynamicImage;
use std::sync::Mutex;

/// Squares smaller than this (in screen px) don't get symbols drawn -
/// they'd be unreadable smudges.
const MIN_SYMBOL_CELL_PX: f32 = 11.0;
/// How close (in squares) the pointer must be to a backstitch line or
/// knot for the eraser / right-click to remove it.
const PICK_RADIUS: f32 = 0.3;
/// Zoom limits, in screen px per square. 100% is `DEFAULT_CELL_PX`.
const MIN_CELL_PX: f32 = 2.0;
const MAX_CELL_PX: f32 = 60.0;
const DEFAULT_CELL_PX: f32 = 16.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tool {
    Full,
    Half(Diagonal),
    ThreeQuarter,
    Quarter,
    Backstitch,
    Knot,
    Fill,
    Erase,
    /// Eyedropper: click a square to select its color.
    Pick,
    /// Drag a rectangle to copy, cut, move, flip or rotate.
    Select,
    /// Stitching mode: click/drag squares to mark them finished.
    Mark,
    /// Drag out a line, rectangle or ellipse of full stitches.
    Shape(Shape),
}

/// The chart clipboard, shared by every chart editor (so a piece copied
/// from one pattern can be pasted into another). In-app only, not the OS
/// clipboard.
static CLIPBOARD: Mutex<Option<Clip>> = Mutex::new(None);

fn clipboard() -> Option<Clip> {
    CLIPBOARD.lock().ok().and_then(|c| c.clone())
}

fn set_clipboard(clip: Clip) {
    if let Ok(mut c) = CLIPBOARD.lock() {
        *c = Some(clip);
    }
}

/// Runs `cmd` on the selection (or, while pasting, on the piece being
/// placed). Returns whether the chart changed.
fn run_command(state: &mut CrossStitchState, cmd: EditCommand) -> bool {
    let selection = state.selection;
    match cmd {
        EditCommand::SelectAll => {
            state.tool = Tool::Select;
            state.pasting = None;
            state.selection = Some(Region {
                x: 0,
                y: 0,
                width: state.chart.width,
                height: state.chart.height,
            });
            false
        }
        EditCommand::Deselect => {
            state.selection = None;
            state.pasting = None;
            state.sel_anchor = None;
            false
        }
        EditCommand::Copy | EditCommand::Cut => {
            let Some(r) = selection else { return false };
            let clip = Clip::copy(&state.chart, r);
            if clip.is_empty() {
                state.edit_note = "Nothing to copy in the selection.".to_string();
                return false;
            }
            set_clipboard(clip);
            state.edit_note = format!("Copied {} x {}.", r.width, r.height);
            if cmd == EditCommand::Cut {
                state.chart.clear_region(r);
                return true;
            }
            false
        }
        EditCommand::Delete => {
            let Some(r) = selection else { return false };
            let before = Clip::copy(&state.chart, r);
            state.chart.clear_region(r);
            !before.is_empty()
        }
        EditCommand::Paste => {
            match clipboard() {
                Some(clip) => {
                    state.tool = Tool::Select;
                    state.selection = None;
                    state.pasting = Some(clip);
                    state.edit_note =
                        "Click to place. Shift+click places another; right-click or Esc stops."
                            .to_string();
                }
                None => state.edit_note = "Nothing copied yet.".to_string(),
            }
            false
        }
        EditCommand::FlipHorizontal | EditCommand::FlipVertical | EditCommand::Rotate => {
            let turn = |c: &Clip| match cmd {
                EditCommand::FlipHorizontal => c.flipped_horizontally(),
                EditCommand::FlipVertical => c.flipped_vertically(),
                _ => c.rotated_clockwise(),
            };
            if let Some(clip) = &state.pasting {
                state.pasting = Some(turn(clip));
                return false;
            }
            let Some(r) = selection else { return false };
            let clip = turn(&Clip::copy(&state.chart, r));
            state.chart.clear_region(r);
            state.chart.paste(&clip, r.x as isize, r.y as isize);
            state.selection = Some(Region {
                x: r.x,
                y: r.y,
                width: clip.width.min(state.chart.width - r.x),
                height: clip.height.min(state.chart.height - r.y),
            });
            true
        }
    }
}

/// The other diagonal - what a half stitch becomes when mirrored.
fn flip_diagonal(d: Diagonal) -> Diagonal {
    match d {
        Diagonal::Slash => Diagonal::Backslash,
        Diagonal::Backslash => Diagonal::Slash,
    }
}

/// The color under the pointer: a full stitch's, or for part stitches
/// the one nearest the pointer (the triangle or corner it's in).
fn floss_at(chart: &Chart, at: &PointerAt) -> Option<u16> {
    let (cx, cy) = at.cell;
    if let Some(i) = chart.get(cx, cy) {
        return Some(i);
    }
    let corner = Corner::nearest(at.p.0 - cx as f32, at.p.1 - cy as f32);
    match chart.partial(cx, cy)? {
        Partial::Half { floss, .. } => Some(*floss),
        Partial::Split {
            diagonal,
            first,
            second,
        } => {
            let (d, is_first) = Partial::split_side(corner);
            let near = if d == *diagonal {
                if is_first {
                    *first
                } else {
                    *second
                }
            } else {
                None
            };
            near.or(*first).or(*second)
        }
        Partial::Quarters(q) => q[corner as usize].or_else(|| q.iter().flatten().next().copied()),
    }
}

/// `at` reflected across the chart's vertical (`mx`) and/or horizontal
/// (`my`) center line.
fn mirrored(at: &PointerAt, w: usize, h: usize, mx: bool, my: bool) -> PointerAt {
    PointerAt {
        p: (
            if mx { w as f32 - at.p.0 } else { at.p.0 },
            if my { h as f32 - at.p.1 } else { at.p.1 },
        ),
        cell: (
            if mx { w - 1 - at.cell.0 } else { at.cell.0 },
            if my { h - 1 - at.cell.1 } else { at.cell.1 },
        ),
        snap: (
            if mx {
                2 * w as u32 - at.snap.0
            } else {
                at.snap.0
            },
            if my {
                2 * h as u32 - at.snap.1
            } else {
                at.snap.1
            },
        ),
    }
}

fn c32(rgb: [u8; 3]) -> Color32 {
    Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}

/// How a picture becomes a chart (besides size and color count) - shared
/// by the Image/Text tabs and this editor's re-render-from-source.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConvertSettings {
    pub skip_background: bool,
    /// `None` = keep free colors (crafts without a catalog).
    pub catalog: Option<Catalog>,
    /// Patches smaller than this many squares are merged into their
    /// surroundings (`Chart::remove_confetti`); 1 = off.
    pub min_speck: usize,
    /// How in-between shades are drawn (see `Dither`).
    pub dither: Dither,
}

impl ConvertSettings {
    pub fn for_craft(craft: GridCraft) -> Self {
        Self {
            skip_background: craft.default_skip_background(),
            catalog: craft.default_catalog(),
            // Removes lone single cells only - the worst offenders in
            // photo imports - without eating deliberate 2-cell details.
            // Pixel art is usually hand-placed, so leave it alone.
            min_speck: if craft == GridCraft::PixelArt { 1 } else { 2 },
            dither: Dither::None,
        }
    }
}

impl Default for ConvertSettings {
    fn default() -> Self {
        Self::for_craft(GridCraft::CrossStitch)
    }
}

/// Quantize `img` to at most `colors` colors, snap to the chosen color
/// catalog, then clear out confetti. The result is a `craft` chart at
/// `fabric`'s cell size, with the craft's default board.
pub fn chart_from_image(
    img: &image::RgbImage,
    colors: usize,
    fabric: Fabric,
    settings: ConvertSettings,
    craft: GridCraft,
) -> Chart {
    let grid = quantize_dithered(img, colors.clamp(1, craft.max_colors()), settings.dither);
    let mut chart =
        Chart::from_color_grid(&grid, fabric, settings.skip_background, settings.catalog);
    chart.craft = craft;
    chart.board = craft.default_board(chart.fabric.count);
    if chart.remove_confetti(settings.min_speck) > 0 {
        chart.remove_unused_floss();
    }
    chart
}

/// Brand, background and speck controls shared with the import tabs.
/// Returns whether anything changed.
pub fn convert_settings_ui(
    ui: &mut egui::Ui,
    id: &str,
    craft: GridCraft,
    s: &mut ConvertSettings,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        changed |= catalog_ui(ui, id, craft, &mut s.catalog);
    });
    changed |= ui
        .checkbox(
            &mut s.skip_background,
            format!("Leave background {}", craft.background_word()),
        )
        .on_hover_text("Treats the most common color around the picture's edge as background and leaves those cells empty.")
        .changed();
    let (_, cells) = craft.cell_word();
    ui.horizontal(|ui| {
        ui.label("Remove specks smaller than");
        changed |= ui
            .add(egui::DragValue::new(&mut s.min_speck).range(1..=20))
            .on_hover_text(format!("Lone {cells} of an in-between color (\"confetti\") are merged into whatever surrounds them. 1 = keep everything; 2 = remove single {cells}."))
            .changed();
        ui.label(cells);
    });
    if dither_ui(ui, &mut s.dither) {
        changed = true;
        // Speck removal would wipe the dither pattern straight back out.
        if s.dither != Dither::None {
            s.min_speck = 1;
        }
    }
    changed
}

/// Dithering choice for picture conversion. Returns whether it changed.
pub fn dither_ui(ui: &mut egui::Ui, dither: &mut Dither) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label("Shading:");
        changed |= ui
            .radio_value(dither, Dither::None, "Flat")
            .on_hover_text("Each square takes the nearest color: clean areas, banding in gradients.")
            .changed();
        changed |= ui
            .radio_value(dither, Dither::FloydSteinberg, "Dithered")
            .on_hover_text("In-between shades become a fine mix of nearby colors - smoother photos, skin and skies, but more color changes to stitch. Turns off speck removal.")
            .changed();
        changed |= ui
            .radio_value(dither, Dither::Ordered, "Pattern")
            .on_hover_text("In-between shades become a regular checker-like pattern - tidier to stitch than Dithered. Turns off speck removal.")
            .changed();
    });
    changed
}

/// Color-catalog picker for `craft`; crafts without catalogs just say
/// colors are free.
fn catalog_ui(
    ui: &mut egui::Ui,
    id: &str,
    craft: GridCraft,
    catalog: &mut Option<Catalog>,
) -> bool {
    let choices = craft.catalogs();
    if choices.is_empty() {
        *catalog = None;
        ui.label("Colors: any (named by nearest common color)");
        return false;
    }
    if catalog.is_none_or(|c| !choices.contains(&c)) {
        *catalog = craft.default_catalog();
    }
    let mut changed = false;
    ui.label(if craft == GridCraft::CrossStitch {
        "Floss brand:"
    } else {
        "Colors from:"
    });
    egui::ComboBox::from_id_salt(id)
        .selected_text(catalog.map_or("", |c| c.display_name()))
        .show_ui(ui, |ui| {
            for &c in choices {
                changed |= ui
                    .selectable_value(catalog, Some(c), c.display_name())
                    .changed();
            }
        });
    changed
}

/// Cell-size dropdown (Aida count, bead size, knitting gauge, quilt
/// square...) for `craft`, plus custom values in the craft's own terms:
/// stitches and rows per 4 in for knitting, finished square inches for
/// quilts, cells per inch otherwise. `per_inch_y` is the row gauge
/// (`None` = square cells). Shared with the import tabs. Returns whether
/// anything changed.
pub fn size_ui(
    ui: &mut egui::Ui,
    id: &str,
    craft: GridCraft,
    per_inch: &mut f32,
    per_inch_y: &mut Option<f32>,
) -> bool {
    let mut changed = false;
    ui.label(match craft {
        GridCraft::CrossStitch => "Fabric:",
        GridCraft::Knitting => "Gauge:",
        _ => "Size:",
    });
    let current = craft
        .size_label_xy(*per_inch, *per_inch_y)
        .map_or_else(|| "Custom".to_string(), str::to_string);
    egui::ComboBox::from_id_salt(id)
        .selected_text(current)
        .show_ui(ui, |ui| {
            for preset in craft.sizes() {
                let selected = craft.size_label_xy(*per_inch, *per_inch_y) == Some(preset.label);
                if ui.selectable_label(selected, preset.label).clicked() {
                    *per_inch = preset.per_inch;
                    *per_inch_y = preset.per_inch_y;
                    changed = true;
                }
            }
        });
    match craft {
        GridCraft::Knitting => {
            // Shown per 4 in, or per 10 cm when metric.
            let span_in = if locale::metric() {
                10.0 / locale::CM_PER_IN
            } else {
                4.0
            };
            let mut sts = *per_inch * span_in;
            let mut rows = per_inch_y.unwrap_or(*per_inch) * span_in;
            let a = ui.add(
                egui::DragValue::new(&mut sts)
                    .range(4.0..=60.0)
                    .speed(0.1)
                    .max_decimals(1)
                    .suffix(" sts"),
            );
            let b = ui.add(
                egui::DragValue::new(&mut rows)
                    .range(4.0..=80.0)
                    .speed(0.1)
                    .max_decimals(1)
                    .suffix(" rows"),
            );
            ui.label(if locale::metric() {
                "/ 10 cm"
            } else {
                "/ 4 in"
            });
            if a.changed() || b.changed() {
                *per_inch = sts / span_in;
                *per_inch_y = Some(rows / span_in);
                changed = true;
            }
        }
        GridCraft::Quilt => {
            let mut inches = 1.0 / per_inch.max(0.01);
            let resp = locale::length_value(ui, &mut inches, 0.5..=12.0);
            ui.label("finished");
            if resp.changed() {
                *per_inch = 1.0 / inches.max(0.125);
                changed = true;
            }
        }
        _ => {
            let (_, cells) = craft.cell_word();
            changed |= ui
                .add(
                    egui::DragValue::new(per_inch)
                        .range(0.5..=60.0)
                        .speed(0.05)
                        .suffix(format!(" {cells}/in")),
                )
                .changed();
        }
    }
    changed
}

/// Floss palette swatch with its symbol on it (a blend shows both
/// threads, split diagonally).
fn swatch(ui: &mut egui::Ui, f: &Floss, size: f32, selected: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
    super::a11y::swatch(&response, &f.label(), selected);
    let painter = ui.painter();
    painter.rect_filled(rect, 2.0, c32(f.rgb));
    if let Some(b) = &f.blend {
        painter.add(egui::Shape::convex_polygon(
            vec![rect.right_top(), rect.right_bottom(), rect.left_bottom()],
            c32(b.rgb),
            egui::Stroke::NONE,
        ));
    }
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        f.symbol,
        egui::FontId::monospace(size * 0.7),
        c32(contrasting_ink(f.display_rgb())),
    );
    let stroke = if selected {
        egui::Stroke::new(2.5_f32, Color32::from_rgb(255, 200, 0))
    } else {
        egui::Stroke::new(1.0_f32, Color32::from_gray(90))
    };
    painter.rect_stroke(rect, 2.0, stroke);
    response
}

/// The catalog a chart's colors come from: the first palette entry's
/// brand when it's one of the craft's catalogs, else the craft default.
fn palette_catalog(chart: &Chart) -> Option<Catalog> {
    let choices = chart.craft.catalogs();
    chart
        .palette
        .iter()
        .find_map(|f| Catalog::for_brand(&f.brand))
        .filter(|c| choices.contains(c))
        .or(chart.craft.default_catalog())
}

/// Whether every palette color fits `craft` (from one of its catalogs,
/// or free colors for a craft without catalogs).
fn palette_fits_craft(chart: &Chart, craft: GridCraft) -> bool {
    let choices = craft.catalogs();
    chart.palette.iter().all(|f| {
        if choices.is_empty() {
            f.is_custom()
        } else {
            Catalog::for_brand(&f.brand).is_some_and(|c| choices.contains(&c))
        }
    })
}

/// Renders the chart's full cells to an image, `scale` pixels per cell,
/// optionally with 1px grid lines. Empty cells are the background color,
/// or transparent for pixel art.
pub fn render_image(chart: &Chart, scale: u32, grid: bool) -> image::RgbaImage {
    let scale = scale.max(1);
    // Knit stitches are shorter than wide; square for everything else.
    let scale_y = ((scale as f32 * chart.fabric.cell_aspect()).round() as u32).max(1);
    let (w, h) = (chart.width as u32 * scale, chart.height as u32 * scale_y);
    let transparent = chart.craft == GridCraft::PixelArt;
    let mut img = image::RgbaImage::new(w, h);
    for (i, cell) in chart.cells.iter().enumerate() {
        let (cx, cy) = ((i % chart.width) as u32, (i / chart.width) as u32);
        let px = match cell.and_then(|c| chart.palette.get(c as usize)) {
            Some(f) => {
                let [r, g, b] = f.display_rgb();
                image::Rgba([r, g, b, 255])
            }
            None if transparent => image::Rgba([0, 0, 0, 0]),
            None => {
                let [r, g, b] = chart.fabric.rgb;
                image::Rgba([r, g, b, 255])
            }
        };
        for dy in 0..scale_y {
            for dx in 0..scale {
                let on_line = grid && scale > 2 && (dx == 0 || dy == 0);
                let p = if on_line {
                    image::Rgba([0, 0, 0, 90])
                } else {
                    px
                };
                img.put_pixel(cx * scale + dx, cy * scale_y + dy, p);
            }
        }
    }
    img
}

/// Distance (in squares) from point `p` to segment `a`-`b`.
fn dist_to_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    };
    let (cx, cy) = (a.0 + t * dx, a.1 + t * dy);
    ((p.0 - cx).powi(2) + (p.1 - cy).powi(2)).sqrt()
}

fn half_to_squares((x, y): (u32, u32)) -> (f32, f32) {
    (x as f32 / 2.0, y as f32 / 2.0)
}

pub struct CrossStitchState {
    pub chart: Chart,
    pub selected: usize,
    tool: Tool,
    cell_px: f32,
    show_symbols: bool,
    texture: Option<TextureHandle>,
    texture_dirty: bool,
    hoop_in: f32,
    hover: String,
    /// Grid point where an in-progress backstitch drag started.
    bs_start: Option<(u32, u32)>,
    /// Square where an in-progress shape drag started, and where the
    /// pointer last was (the end, if the button is let go off the chart).
    shape_anchor: Option<(usize, usize)>,
    shape_end: (usize, usize),
    /// Rectangles and ellipses are filled rather than outlines.
    shape_filled: bool,
    /// The Text tool's window.
    text_stamp: super::text_stamp::TextStamp,
    /// The drawing tool to go back to after a one-off eyedropper pick.
    tool_before_pick: Tool,
    /// The selected rectangle (Select tool).
    selection: Option<Region>,
    /// Square where an in-progress selection drag started.
    sel_anchor: Option<(usize, usize)>,
    /// A copied piece following the pointer, waiting to be placed.
    pasting: Option<Clip>,
    /// Feedback from the last selection/clipboard command.
    edit_note: String,
    /// Dim every square that doesn't use the selected color.
    highlight: bool,
    /// Cached `Chart::progress` (counting is a full pass over the chart),
    /// cleared whenever the chart changes.
    progress: Option<Progress>,
    /// Draw mirrored across the vertical / horizontal center line.
    mirror_x: bool,
    mirror_y: bool,
    /// Scroll position to apply on the next frame (zoom-at-pointer,
    /// panning, "Fit").
    scroll_to: Option<egui::Vec2>,
    /// Size of the chart's visible area last frame, for "Fit".
    view_size: egui::Vec2,
    /// Kept (with the settings that produced the chart) when the chart
    /// came from Image/Text import, so resizing re-renders from the
    /// original instead of cropping - same reasoning as
    /// `ColorworkGridState::source_image`.
    source_image: Option<DynamicImage>,
    colors: usize,
    filter: ResizeFilter,
    convert: ConvertSettings,
    /// Catalog for "Add floss" / blends / re-matching; `None` = free
    /// colors.
    catalog: Option<Catalog>,
    /// Color for "Add color" when the craft has no catalog.
    free_color: [u8; 3],
    craft_note: String,
    png_scale: u32,
    png_grid: bool,
    /// Knitting: floats longer than this are flagged.
    max_float: usize,
    png_result: String,
    cleanup_min: usize,
    cleanup_result: String,
    floss_query: String,
    suggest_color: [u8; 3],
    blend_code: String,
}

impl CrossStitchState {
    pub fn new(chart: Chart) -> Self {
        let convert = ConvertSettings::for_craft(chart.craft);
        let catalog = palette_catalog(&chart);
        Self {
            chart,
            selected: 0,
            tool: Tool::Full,
            cell_px: DEFAULT_CELL_PX,
            show_symbols: true,
            texture: None,
            texture_dirty: true,
            hoop_in: 8.0,
            hover: String::new(),
            bs_start: None,
            shape_anchor: None,
            shape_end: (0, 0),
            shape_filled: false,
            text_stamp: Default::default(),
            tool_before_pick: Tool::Full,
            selection: None,
            sel_anchor: None,
            pasting: None,
            edit_note: String::new(),
            highlight: false,
            progress: None,
            mirror_x: false,
            mirror_y: false,
            scroll_to: None,
            view_size: egui::Vec2::ZERO,
            source_image: None,
            colors: 8,
            filter: ResizeFilter::Nearest,
            convert,
            catalog,
            free_color: [200, 60, 60],
            craft_note: String::new(),
            png_scale: 10,
            png_grid: false,
            max_float: abyssal_thread_crossstitch::knit::DEFAULT_MAX_FLOAT,
            png_result: String::new(),
            cleanup_min: 2,
            cleanup_result: String::new(),
            floss_query: String::new(),
            suggest_color: [120, 170, 90],
            blend_code: String::new(),
        }
    }

    pub fn from_import(
        chart: Chart,
        source: DynamicImage,
        colors: usize,
        filter: ResizeFilter,
        convert: ConvertSettings,
    ) -> Self {
        let mut s = Self::new(chart);
        s.source_image = Some(source);
        s.colors = colors;
        s.filter = filter;
        s.convert = convert;
        s.catalog = convert.catalog;
        s
    }

    /// Swap in a freshly parsed chart (after undo/redo or a text edit)
    /// while keeping editor state like the selected floss and zoom.
    pub fn replace_chart(&mut self, chart: Chart) {
        if chart.craft != self.chart.craft {
            self.catalog = palette_catalog(&chart);
            self.convert = ConvertSettings::for_craft(chart.craft);
            if !chart.craft.has_part_stitches()
                && !(chart.craft.has_triangles() && self.tool == Tool::ThreeQuarter)
            {
                self.tool = Tool::Full;
            }
        }
        self.chart = chart;
        self.progress = None;
        self.selected = self
            .selected
            .min(self.chart.palette.len().saturating_sub(1));
        if self
            .selection
            .is_some_and(|r| r.x + r.width > self.chart.width || r.y + r.height > self.chart.height)
        {
            self.selection = None;
        }
        self.texture_dirty = true;
    }

    /// The squares a shape dragged from `a` to `b` covers, plus their
    /// mirror images, clipped to the chart.
    fn shape_preview(
        &self,
        shape: Shape,
        a: (usize, usize),
        b: (usize, usize),
        constrain: bool,
    ) -> Vec<(usize, usize)> {
        let (w, h) = (self.chart.width, self.chart.height);
        let mut cells: Vec<(usize, usize)> =
            abyssal_thread_crossstitch::shape_cells(shape, a, b, self.shape_filled, constrain)
                .into_iter()
                .filter(|&(x, y)| x < w && y < h)
                .collect();
        let base = cells.clone();
        for (x, y) in base {
            if self.mirror_x {
                cells.push((w - 1 - x, y));
            }
            if self.mirror_y {
                cells.push((x, h - 1 - y));
            }
            if self.mirror_x && self.mirror_y {
                cells.push((w - 1 - x, h - 1 - y));
            }
        }
        cells.sort_unstable();
        cells.dedup();
        cells
    }

    /// Draws a shape in full stitches of the selected color. Returns
    /// whether the chart changed.
    fn draw_shape(
        &mut self,
        shape: Shape,
        a: (usize, usize),
        b: (usize, usize),
        constrain: bool,
    ) -> bool {
        if self.chart.palette.is_empty() {
            return false;
        }
        let sel = Some(self.selected as u16);
        let mut changed = false;
        for (x, y) in self.shape_preview(shape, a, b, constrain) {
            let before = (self.chart.get(x, y), self.chart.partial(x, y).cloned());
            self.chart.set(x, y, sel);
            changed |= (self.chart.get(x, y), self.chart.partial(x, y).cloned()) != before;
        }
        changed
    }

    /// Turns a Text tool result into a piece to place, in the selected
    /// color, following the pointer like a paste.
    fn start_text_paste(&mut self, mask: &super::text_stamp::Mask) {
        let Some(floss) = self.chart.palette.get(self.selected).cloned() else {
            return;
        };
        self.pasting = Some(Clip {
            width: mask.width,
            height: mask.height,
            cells: mask.cells.iter().map(|&on| on.then_some(0)).collect(),
            partials: Default::default(),
            backstitches: Vec::new(),
            knots: Vec::new(),
            palette: vec![floss],
        });
        self.tool = Tool::Select;
        self.selection = None;
        self.shape_anchor = None;
        self.edit_note =
            "Click where the text's top-left corner goes. Shift+click places it again; right-click or Esc stops."
                .to_string();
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
    /// menu). Returns whether the chart changed.
    pub fn run_edit(&mut self, cmd: EditCommand) -> bool {
        let changed = run_command(self, cmd);
        if changed {
            self.texture_dirty = true;
        }
        changed
    }

    fn rebuild_texture_if_needed(&mut self, ctx: &egui::Context) {
        if self.texture.is_some() && !self.texture_dirty {
            return;
        }
        let grid: ColorGrid = self.chart.to_color_grid();
        let image = ColorImage {
            size: [grid.width, grid.height],
            pixels: grid.cells.iter().map(|&c| c32(c)).collect(),
        };
        self.texture = Some(ctx.load_texture("xstitch_chart", image, TextureOptions::NEAREST));
        self.texture_dirty = false;
    }

    fn rerender(&mut self, width: usize, height: usize) {
        let Some(src) = &self.source_image else {
            return;
        };
        let resized = resize_exact(src, width.max(1) as u32, height.max(1) as u32, self.filter);
        let name = self.chart.name.clone();
        let board = self.chart.board;
        let mut chart = chart_from_image(
            &resized,
            self.colors,
            self.chart.fabric.clone(),
            self.convert,
            self.chart.craft,
        );
        chart.name = name;
        chart.board = board;
        self.replace_chart(chart);
    }

    /// Chart rows per chart column that keep the source picture's
    /// proportions - the picture's height/width, adjusted for cells that
    /// aren't square (a knit chart needs more rows than columns for the
    /// same shape, since each row is shorter than a stitch is wide).
    fn source_aspect(&self) -> Option<f32> {
        self.source_image.as_ref().map(|s| {
            s.height().max(1) as f32 / s.width().max(1) as f32 / self.chart.fabric.cell_aspect()
        })
    }

    fn resize(&mut self, width: usize, height: usize) {
        if self.source_image.is_some() {
            self.rerender(width, height);
        } else {
            self.chart.crop_or_pad(width, height);
            self.texture_dirty = true;
        }
    }

    /// Largest re-render (keeping the source's aspect) whose stitched
    /// area fits `hoop_in`. Binary search on width - `fits_in_hoop` is
    /// monotonic in size for a fixed source image, near enough.
    fn fit_to_hoop(&mut self) {
        let Some(aspect) = self.source_aspect() else {
            return;
        };
        let count = self.chart.fabric.count;
        let (mut lo, mut hi) = (1usize, ((self.hoop_in * count).ceil() as usize).max(2));
        let height_for = |w: usize| ((w as f32 * aspect).round() as usize).max(1);
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            self.rerender(mid, height_for(mid));
            if self.chart.fits_in_hoop(self.hoop_in) {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        self.rerender(lo, height_for(lo));
    }

    /// Removes backstitch lines and knots within `PICK_RADIUS` of `p`
    /// (in squares). Returns whether anything was removed.
    fn erase_lines_near(&mut self, p: (f32, f32)) -> bool {
        let (nb, nk) = (self.chart.backstitches.len(), self.chart.knots.len());
        self.chart.backstitches.retain(|b| {
            dist_to_segment(p, half_to_squares(b.from), half_to_squares(b.to)) > PICK_RADIUS
        });
        self.chart.knots.retain(|k| {
            let (kx, ky) = half_to_squares(k.at);
            ((kx - p.0).powi(2) + (ky - p.1).powi(2)).sqrt() > PICK_RADIUS
        });
        nb != self.chart.backstitches.len() || nk != self.chart.knots.len()
    }
}

/// Where the pointer is on the chart.
struct PointerAt {
    /// Position in squares.
    p: (f32, f32),
    /// Square under the pointer.
    cell: (usize, usize),
    /// Nearest grid point, half-square units.
    snap: (u32, u32),
}

/// Applies the current tool at `at`. Returns whether the chart changed.
fn apply_tool(state: &mut CrossStitchState, at: &PointerAt, input: &ToolInput) -> bool {
    let (cx, cy) = at.cell;
    let sel = (!state.chart.palette.is_empty()).then_some(state.selected as u16);
    let chart = &mut state.chart;
    let before_cell = (chart.get(cx, cy), chart.partial(cx, cy).cloned());
    let square_changed = |c: &Chart| (c.get(cx, cy), c.partial(cx, cy).cloned()) != before_cell;

    match state.tool {
        Tool::Full | Tool::Half(_) | Tool::ThreeQuarter | Tool::Quarter if input.secondary_down => {
            chart.clear_square(cx, cy);
            square_changed(chart)
        }
        Tool::Full => {
            let (Some(sel), true) = (sel, input.primary_down) else {
                return false;
            };
            chart.set(cx, cy, Some(sel));
            square_changed(chart)
        }
        Tool::Half(diagonal) => {
            let (Some(floss), true) = (sel, input.primary_down) else {
                return false;
            };
            chart.set_partial(cx, cy, Partial::Half { diagonal, floss });
            square_changed(chart)
        }
        Tool::ThreeQuarter => {
            let (Some(sel), true) = (sel, input.primary_down) else {
                return false;
            };
            let (fx, fy) = (at.p.0 - cx as f32, at.p.1 - cy as f32);
            let (diagonal, is_first) = Partial::split_side(Corner::nearest(fx, fy));
            let (mut first, mut second) = match chart.partial(cx, cy) {
                Some(Partial::Split {
                    diagonal: d,
                    first,
                    second,
                }) if *d == diagonal => (*first, *second),
                _ => (None, None),
            };
            if is_first {
                first = Some(sel);
            } else {
                second = Some(sel);
            }
            chart.set_partial(
                cx,
                cy,
                Partial::Split {
                    diagonal,
                    first,
                    second,
                },
            );
            square_changed(chart)
        }
        Tool::Quarter => {
            let (Some(sel), true) = (sel, input.primary_down) else {
                return false;
            };
            let (fx, fy) = (at.p.0 - cx as f32, at.p.1 - cy as f32);
            let mut q = match chart.partial(cx, cy) {
                Some(Partial::Quarters(q)) => *q,
                _ => [None; 4],
            };
            q[Corner::nearest(fx, fy) as usize] = Some(sel);
            chart.set_partial(cx, cy, Partial::Quarters(q));
            square_changed(chart)
        }
        Tool::Fill => {
            if input.clicked {
                if let Some(sel) = sel {
                    chart.flood_fill(cx, cy, Some(sel));
                }
            } else if input.secondary_clicked {
                chart.flood_fill(cx, cy, None);
            }
            square_changed(chart)
        }
        Tool::Knot => {
            if input.secondary_clicked {
                return state.erase_lines_near(at.p);
            }
            let (Some(floss), true) = (sel, input.clicked) else {
                return false;
            };
            let knot = Knot { at: at.snap, floss };
            match chart.knots.iter_mut().find(|k| k.at == at.snap) {
                Some(k) if *k == knot => false,
                Some(k) => {
                    *k = knot;
                    true
                }
                None => {
                    chart.knots.push(knot);
                    true
                }
            }
        }
        Tool::Backstitch => {
            if input.secondary_clicked {
                return state.erase_lines_near(at.p);
            }
            if input.primary_pressed {
                state.bs_start = Some(at.snap);
            }
            if input.primary_released {
                if let (Some(from), Some(floss)) = (state.bs_start.take(), sel) {
                    let b = Backstitch {
                        from,
                        to: at.snap,
                        floss,
                    };
                    let dup = state.chart.backstitches.iter().any(|o| {
                        o.floss == floss
                            && ((o.from, o.to) == (b.from, b.to)
                                || (o.from, o.to) == (b.to, b.from))
                    });
                    if from != at.snap && !dup {
                        state.chart.backstitches.push(b);
                        return true;
                    }
                }
            }
            false
        }
        // Selecting, marking and shapes have their own input handling.
        Tool::Select | Tool::Mark | Tool::Shape(_) => false,
        Tool::Pick => {
            if input.clicked {
                if let Some(i) = floss_at(chart, at) {
                    state.selected = i as usize;
                    state.tool = state.tool_before_pick;
                }
            }
            false
        }
        Tool::Erase => {
            if !(input.primary_down || input.secondary_down) {
                return false;
            }
            chart.clear_square(cx, cy);
            let squares = square_changed(chart);
            state.erase_lines_near(at.p) || squares
        }
    }
}

/// `apply_tool`, plus the same action reflected across whichever center
/// lines mirroring is on for. Backstitch and the eyedropper aren't
/// mirrored. Returns whether the chart changed.
fn apply_tool_mirrored(state: &mut CrossStitchState, at: &PointerAt, input: &ToolInput) -> bool {
    let (w, h) = (state.chart.width, state.chart.height);
    // The tool in use for this action: a Pick click switches back to the
    // previous tool inside `apply_tool`, and that must not then paint the
    // mirrored squares.
    let used = state.tool;
    let mut changed = apply_tool(state, at, input);
    let mirrors = [
        (true, false, state.mirror_x),
        (false, true, state.mirror_y),
        (true, true, state.mirror_x && state.mirror_y),
    ];
    if !matches!(used, Tool::Backstitch | Tool::Pick | Tool::Select) {
        for (mx, my, on) in mirrors {
            if !on {
                continue;
            }
            let m = mirrored(at, w, h, mx, my);
            let same_spot = if state.tool == Tool::Knot {
                m.snap == at.snap
            } else {
                m.cell == at.cell
            };
            if same_spot {
                continue;
            }
            // A mirrored half stitch leans the other way (unless it's
            // mirrored both ways, which is a half turn).
            let tool = state.tool;
            if let Tool::Half(d) = tool {
                if mx != my {
                    state.tool = Tool::Half(flip_diagonal(d));
                }
            }
            changed |= apply_tool(state, &m, input);
            state.tool = tool;
        }
    }
    changed
}

/// Pointer handling for the Select tool: drag out a rectangle, or place
/// the piece being pasted. Returns whether the chart changed.
fn select_input(
    state: &mut CrossStitchState,
    cell: (usize, usize),
    input: &ToolInput,
    shift: bool,
) -> bool {
    if let Some(clip) = &state.pasting {
        if input.secondary_clicked {
            state.pasting = None;
            return false;
        }
        if !input.clicked {
            return false;
        }
        let (w, h) = (clip.width, clip.height);
        let changed = state.chart.paste(clip, cell.0 as isize, cell.1 as isize);
        state.selection = Some(Region {
            x: cell.0,
            y: cell.1,
            width: w.min(state.chart.width - cell.0),
            height: h.min(state.chart.height - cell.1),
        });
        if !shift {
            state.pasting = None;
            state.edit_note.clear();
        }
        return changed;
    }
    if input.secondary_clicked {
        state.selection = None;
        return false;
    }
    if input.primary_pressed {
        state.sel_anchor = Some(cell);
    }
    if let (Some(anchor), true) = (state.sel_anchor, input.primary_down) {
        state.selection = Some(Region::spanning(anchor, cell));
    }
    if input.primary_released {
        state.sel_anchor = None;
    }
    false
}

/// Single-key tool shortcuts (no modifiers), shown in each tool's tooltip.
fn tool_key(tool: Tool) -> Option<(egui::Key, &'static str)> {
    use egui::Key;
    Some(match tool {
        Tool::Full => (Key::D, "D"),
        Tool::Fill => (Key::F, "F"),
        Tool::Erase => (Key::E, "E"),
        Tool::Pick => (Key::I, "I"),
        Tool::Select => (Key::S, "S"),
        Tool::Backstitch => (Key::B, "B"),
        Tool::Knot => (Key::K, "K"),
        Tool::Mark => (Key::M, "M"),
        Tool::Shape(Shape::Line) => (Key::L, "L"),
        Tool::Shape(Shape::Rectangle) => (Key::R, "R"),
        Tool::Shape(Shape::Ellipse) => (Key::O, "O"),
        _ => return None,
    })
}

struct ToolInput {
    primary_down: bool,
    secondary_down: bool,
    primary_pressed: bool,
    primary_released: bool,
    clicked: bool,
    secondary_clicked: bool,
}

/// Returns `true` when the chart changed (the caller re-serializes it -
/// see `GoblinApp::sync_dsl_from_xstitch`).
pub fn show(ui: &mut egui::Ui, state: &mut CrossStitchState) -> bool {
    let mut modified = false;

    egui::SidePanel::left("xstitch_side")
        .resizable(true)
        .default_width(310.0)
        .show_inside(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                modified |= side_panel(ui, state);
            });
        });

    ui.horizontal_wrapped(|ui| {
        let craft = state.chart.craft;
        let (cell_one, cells) = craft.cell_word();
        let full_tip = format!("Click or drag to place {cells}. Right-click/drag removes them.");
        let fill_tip = format!("Fill the connected area of the same color (or empty). Right-click empties it. Places one {cell_one} per cell.");
        ui.label("Tool:");
        let tools = [
            (Tool::Full, if craft.has_part_stitches() { "Full \u{2716}" } else { "Draw" }, full_tip.as_str()),
            (Tool::ThreeQuarter, "\u{be}", "Three-quarter stitch toward the corner you click nearest."),
            (Tool::Half(Diagonal::Slash), "Half /", "Half stitch, bottom-left to top-right."),
            (Tool::Half(Diagonal::Backslash), "Half \\", "Half stitch, top-left to bottom-right."),
            (Tool::Quarter, "\u{bc}", "Quarter stitch in the corner you click nearest."),
            (Tool::Backstitch, "Backstitch", "Drag between grid points (corners, edge midpoints or square centers). Right-click a line to remove it."),
            (Tool::Knot, "Knot \u{2022}", "Click a grid point to place a French knot. Right-click removes."),
            (Tool::Shape(Shape::Line), "Line", "Drag a straight line. Hold Shift for horizontal, vertical or 45 degrees. Right-click cancels."),
            (Tool::Shape(Shape::Rectangle), "Rectangle", "Drag a rectangle (outline, or filled with the Filled box). Hold Shift for a square. Right-click cancels."),
            (Tool::Shape(Shape::Ellipse), "Ellipse", "Drag an ellipse (outline, or filled with the Filled box). Hold Shift for a circle. Right-click cancels."),
            (Tool::Fill, "Fill", fill_tip.as_str()),
            (Tool::Erase, "Erase", "Removes everything under the pointer."),
            (Tool::Pick, "Pick", "Eyedropper: click a square to select its color, then go back to the tool you were using. Alt+click does the same with any tool."),
            (Tool::Select, "Select", "Drag a rectangle, then copy (Ctrl+C), cut (Ctrl+X), delete (Del), flip or rotate it. Ctrl+V pastes; Ctrl+A selects everything."),
            (Tool::Mark, "Mark done \u{2714}", "Stitching mode: click or drag over squares you've finished to mark them done; right-click or right-drag unmarks. Progress is saved in the pattern file."),
        ];
        let typing = ui.ctx().wants_keyboard_input();
        for (tool, label, tip) in tools {
            let allowed = match tool {
                Tool::Full
                | Tool::Fill
                | Tool::Erase
                | Tool::Pick
                | Tool::Select
                | Tool::Mark
                | Tool::Shape(_) => true,
                Tool::ThreeQuarter => craft.has_triangles(),
                _ => craft.has_part_stitches(),
            };
            if !allowed {
                continue;
            }
            let (label, tip) = if tool == Tool::ThreeQuarter && craft == GridCraft::Quilt {
                ("Triangle (HST)", "Half-square triangle: click near a corner to fill that corner's triangle with the selected fabric (the other half keeps its fabric, or the background).")
            } else {
                (label, tip)
            };
            let tip = match tool_key(tool) {
                Some((_, key)) => format!("{tip} ({key})"),
                None => tip.to_string(),
            };
            let key_pressed = !typing
                && tool_key(tool).is_some_and(|(key, _)| {
                    ui.input(|i| i.modifiers.is_none() && i.key_pressed(key))
                });
            if ui.selectable_label(state.tool == tool, label).on_hover_text(tip).clicked()
                || (key_pressed && state.tool != tool)
            {
                if tool == Tool::Pick && state.tool != Tool::Pick {
                    state.tool_before_pick = state.tool;
                }
                if tool != Tool::Select {
                    state.pasting = None;
                    state.selection = None;
                }
                state.tool = tool;
                state.bs_start = None;
                state.shape_anchor = None;
            }
        }
        if matches!(state.tool, Tool::Shape(Shape::Rectangle | Shape::Ellipse)) {
            ui.checkbox(&mut state.shape_filled, "Filled");
        }
        let text_key = !typing && ui.input(|i| i.modifiers.is_none() && i.key_pressed(egui::Key::T));
        if ui
            .add_enabled(!state.chart.palette.is_empty(), egui::Button::new("Text..."))
            .on_hover_text("Type words and place them on the chart in the selected color (T).")
            .clicked()
            || (text_key && !state.chart.palette.is_empty())
        {
            state.text_stamp.open = true;
        }
    });
    let stamp_color = state
        .chart
        .palette
        .get(state.selected)
        .map_or([0, 0, 0], |f| f.display_rgb());
    if let Some(mask) = state.text_stamp.show(ui.ctx(), stamp_color) {
        state.start_text_paste(&mask);
    }
    // Selection / clipboard commands: buttons while selecting, and the
    // usual shortcuts whenever the chart editor is showing.
    let mut command = edit::from_keyboard(ui.ctx());
    if state.tool == Tool::Select {
        let size = state.selection.map(|r| (r.width, r.height));
        if let Some(cmd) = edit::toolbar(ui, state.edit_state(), size, &state.edit_note) {
            command = Some(cmd);
        }
    }
    if let Some(cmd) = command {
        modified |= state.run_edit(cmd);
    }
    if state.tool == Tool::Mark {
        modified |= progress_bar(ui, state);
    }

    ui.horizontal_wrapped(|ui| {
        ui.label("Zoom:").on_hover_text(
            "Ctrl+scroll over the chart to zoom. Middle-drag or Space+drag to move around.",
        );
        ui.add(egui::Slider::new(&mut state.cell_px, MIN_CELL_PX..=MAX_CELL_PX).show_value(false));
        ui.label(format!("{:.0}%", state.cell_px / DEFAULT_CELL_PX * 100.0));
        if ui
            .button("Fit")
            .on_hover_text("Zoom to show the whole chart")
            .clicked()
        {
            let (w, h) = (state.chart.width as f32, state.chart.height as f32);
            let aspect = state.chart.fabric.cell_aspect();
            if state.view_size.x > 0.0 && w > 0.0 && h > 0.0 {
                state.cell_px = (state.view_size.x / w)
                    .min(state.view_size.y / (h * aspect))
                    .clamp(MIN_CELL_PX, MAX_CELL_PX);
                state.scroll_to = Some(egui::Vec2::ZERO);
            }
        }
        if ui.button("100%").clicked() {
            state.cell_px = DEFAULT_CELL_PX;
        }
        ui.separator();
        let mirror_tip = if state.tool == Tool::Backstitch {
            "Mirroring doesn't apply to backstitch."
        } else {
            "Everything you draw is repeated on the other side of the chart's center line."
        };
        ui.checkbox(&mut state.mirror_x, "Mirror left/right")
            .on_hover_text(mirror_tip);
        ui.checkbox(&mut state.mirror_y, "Mirror top/bottom")
            .on_hover_text(mirror_tip);
        ui.separator();
        ui.checkbox(&mut state.show_symbols, "Symbols");
        ui.checkbox(&mut state.highlight, "Highlight color").on_hover_text(
            "Dim every square that doesn't use the selected color, to find what's left to stitch in it. Pick another color in the list to switch.",
        );
        ui.separator();
        ui.label(&state.hover);
    });
    ui.separator();

    state.rebuild_texture_if_needed(ui.ctx());
    let Some(texture) = state.texture.clone() else {
        return modified;
    };
    // Cells are `cw` x `ch` on screen - knit stitches are wider than
    // tall; every other craft has square cells. `cmin` sizes symbols and
    // strokes so they fit either way.
    let (cw, ch) = (
        state.cell_px,
        state.cell_px * state.chart.fabric.cell_aspect(),
    );
    let cmin = cw.min(ch);
    let (w, h) = (state.chart.width, state.chart.height);
    let size = egui::vec2(w as f32 * cw, h as f32 * ch);

    let mut area = egui::ScrollArea::both();
    if let Some(offset) = state.scroll_to.take() {
        area = area.scroll_offset(offset);
    }
    let scroll = area.show(ui, |ui| {
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
        super::a11y::canvas(
            &response,
            format!(
                "Chart, {w} wide by {h} tall. {}",
                if state.hover.is_empty() {
                    "Point at a square to hear what's in it."
                } else {
                    state.hover.as_str()
                }
            ),
        );
        let painter = ui.painter_at(ui.clip_rect());
        painter.image(
            texture.id(),
            rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        let to_screen = |(x, y): (f32, f32)| rect.min + egui::vec2(x * cw, y * ch);

        // Only the visible part of the chart gets lines/symbols/parts.
        let visible = ui.clip_rect().intersect(rect);
        let col0 = (((visible.min.x - rect.min.x) / cw).floor().max(0.0)) as usize;
        let col1 = ((((visible.max.x - rect.min.x) / cw).ceil()) as usize).min(w);
        let row0 = (((visible.min.y - rect.min.y) / ch).floor().max(0.0)) as usize;
        let row1 = ((((visible.max.y - rect.min.y) / ch).ceil()) as usize).min(h);
        let symbols = state.show_symbols && cmin >= MIN_SYMBOL_CELL_PX;
        let palette = &state.chart.palette;
        let floss = |i: u16| palette.get(i as usize);

        if symbols {
            let font = egui::FontId::monospace(cmin * 0.72);
            for y in row0..row1 {
                for x in col0..col1 {
                    if let Some(f) = state.chart.get(x, y).and_then(floss) {
                        painter.text(
                            to_screen((x as f32 + 0.5, y as f32 + 0.5)),
                            egui::Align2::CENTER_CENTER,
                            f.symbol,
                            font.clone(),
                            c32(contrasting_ink(f.display_rgb())),
                        );
                    }
                }
            }
        }

        for (&(y, x), p) in state
            .chart
            .partials
            .range((row0, 0)..(row1, 0))
            .filter(|(&(_, x), _)| (col0..col1).contains(&x))
        {
            let at = |(dx, dy): (f32, f32)| to_screen((x as f32 + dx, y as f32 + dy));
            match p {
                Partial::Half { diagonal, floss: i } => {
                    let Some(f) = floss(*i) else { continue };
                    let [a, b] = half_stitch_ends(*diagonal).map(at);
                    painter
                        .line_segment([a, b], egui::Stroke::new(cmin * 0.3, c32(f.display_rgb())));
                }
                Partial::Split {
                    diagonal,
                    first,
                    second,
                } => {
                    for (side, v) in [(true, first), (false, second)] {
                        let Some(f) = v.and_then(floss) else { continue };
                        let pts = split_triangle(*diagonal, side);
                        painter.add(egui::Shape::convex_polygon(
                            pts.iter().map(|&p| at(p)).collect(),
                            c32(f.display_rgb()),
                            egui::Stroke::NONE,
                        ));
                        if symbols {
                            let centroid = (
                                pts.iter().map(|p| p.0).sum::<f32>() / 3.0,
                                pts.iter().map(|p| p.1).sum::<f32>() / 3.0,
                            );
                            painter.text(
                                at(centroid),
                                egui::Align2::CENTER_CENTER,
                                f.symbol,
                                egui::FontId::monospace(cmin * 0.4),
                                c32(contrasting_ink(f.display_rgb())),
                            );
                        }
                    }
                }
                Partial::Quarters(q) => {
                    for corner in Corner::ALL {
                        let Some(f) = q[corner as usize].and_then(floss) else {
                            continue;
                        };
                        let (ox, oy) = quarter_origin(corner);
                        painter.rect_filled(
                            egui::Rect::from_min_size(at((ox, oy)), egui::vec2(cw / 2.0, ch / 2.0)),
                            0.0,
                            c32(f.display_rgb()),
                        );
                    }
                }
            }
        }

        // Highlight: dim squares without the selected color.
        if state.highlight {
            let sel = state.selected as u16;
            let dim = Color32::from_rgba_unmultiplied(17, 14, 20, 200);
            for y in row0..row1 {
                for x in col0..col1 {
                    let uses = state.chart.get(x, y) == Some(sel)
                        || state
                            .chart
                            .partial(x, y)
                            .is_some_and(|p| p.flosses().contains(&sel));
                    if !uses {
                        let (fx, fy) = (x as f32, y as f32);
                        painter.rect_filled(
                            egui::Rect::from_min_max(
                                to_screen((fx, fy)),
                                to_screen((fx + 1.0, fy + 1.0)),
                            ),
                            0.0,
                            dim,
                        );
                    }
                }
            }
        }
        // Finished squares: shaded, with a tick once there's room.
        let shade = Color32::from_rgba_unmultiplied(17, 14, 20, 150);
        let tick = egui::Stroke::new((cmin * 0.1).max(1.0), Color32::from_rgb(233, 225, 231));
        for &(y, x) in state
            .chart
            .done
            .range((row0, 0)..(row1, 0))
            .filter(|&&(y, x)| (col0..col1).contains(&x) && state.chart.is_done(x, y))
        {
            let (fx, fy) = (x as f32, y as f32);
            painter.rect_filled(
                egui::Rect::from_min_max(to_screen((fx, fy)), to_screen((fx + 1.0, fy + 1.0))),
                0.0,
                shade,
            );
            if cmin >= 8.0 {
                let at = |dx: f32, dy: f32| to_screen((fx + dx, fy + dy));
                painter.line_segment([at(0.22, 0.52), at(0.42, 0.72)], tick);
                painter.line_segment([at(0.42, 0.72), at(0.78, 0.3)], tick);
            }
        }

        if cmin >= 5.0 {
            let thin = egui::Stroke::new(1.0_f32, Color32::from_black_alpha(50));
            let heavy = egui::Stroke::new(1.5_f32, Color32::from_black_alpha(170));
            for c in col0..=col1 {
                let x = rect.min.x + c as f32 * cw;
                let s = if state.chart.is_heavy_col_line(c) {
                    heavy
                } else {
                    thin
                };
                painter.line_segment(
                    [egui::pos2(x, visible.min.y), egui::pos2(x, visible.max.y)],
                    s,
                );
            }
            for r in row0..=row1 {
                let y = rect.min.y + r as f32 * ch;
                let s = if state.chart.is_heavy_row_line(r) {
                    heavy
                } else {
                    thin
                };
                painter.line_segment(
                    [egui::pos2(visible.min.x, y), egui::pos2(visible.max.x, y)],
                    s,
                );
            }
        }

        // Pegboard/baseplate boundaries, so the chart can be built one
        // board at a time.
        if let Some((bw, bh)) = state.chart.board {
            let board_stroke = egui::Stroke::new(2.5_f32, Color32::from_rgb(220, 40, 40));
            for c in (0..=w).step_by(bw.max(1)) {
                let x = rect.min.x + c as f32 * cw;
                painter.line_segment(
                    [egui::pos2(x, rect.min.y), egui::pos2(x, rect.max.y)],
                    board_stroke,
                );
            }
            for r in (0..=h).step_by(bh.max(1)) {
                let y = rect.min.y + r as f32 * ch;
                painter.line_segment(
                    [egui::pos2(rect.min.x, y), egui::pos2(rect.max.x, y)],
                    board_stroke,
                );
            }
        }

        let bs_width = (cmin * 0.16).max(2.0);
        let outline = egui::Stroke::new(bs_width + 2.0, Color32::from_black_alpha(120));
        for b in &state.chart.backstitches {
            let Some(f) = floss(b.floss) else { continue };
            let seg = [
                to_screen(half_to_squares(b.from)),
                to_screen(half_to_squares(b.to)),
            ];
            painter.line_segment(seg, outline);
            painter.line_segment(seg, egui::Stroke::new(bs_width, c32(f.display_rgb())));
        }
        let knot_r = (cmin * 0.25).max(2.5);
        for k in &state.chart.knots {
            let Some(f) = floss(k.floss) else { continue };
            let c = to_screen(half_to_squares(k.at));
            painter.circle(
                c,
                knot_r,
                c32(f.display_rgb()),
                egui::Stroke::new(1.0_f32, Color32::BLACK),
            );
        }

        let axis = egui::Stroke::new(2.0_f32, Color32::from_rgba_unmultiplied(90, 200, 255, 200));
        if state.mirror_x {
            let x = rect.center().x;
            painter.line_segment([egui::pos2(x, rect.min.y), egui::pos2(x, rect.max.y)], axis);
        }
        if state.mirror_y {
            let y = rect.center().y;
            painter.line_segment([egui::pos2(rect.min.x, y), egui::pos2(rect.max.x, y)], axis);
        }

        if state.tool == Tool::Select && state.pasting.is_none() {
            if let Some(r) = state.selection {
                let sel = egui::Rect::from_min_max(
                    to_screen((r.x as f32, r.y as f32)),
                    to_screen(((r.x + r.width) as f32, (r.y + r.height) as f32)),
                );
                painter.rect_filled(sel, 0.0, Color32::from_rgba_unmultiplied(90, 200, 255, 30));
                painter.rect_stroke(sel, 0.0, egui::Stroke::new(3.0_f32, Color32::BLACK));
                painter.rect_stroke(
                    sel,
                    0.0,
                    egui::Stroke::new(1.5_f32, Color32::from_rgb(90, 200, 255)),
                );
            }
        }

        // Navigation: Ctrl+scroll zooms around the pointer; middle-drag
        // or Space+drag pans. `scroll_to` is applied next frame.
        let viewport = ui.clip_rect();
        let offset = viewport.min - rect.min;
        let typing = ui.ctx().wants_keyboard_input();
        let (zoom, pan_delta, panning) = ui.input(|i| {
            let space = !typing && i.key_down(egui::Key::Space);
            let panning = i.pointer.middle_down() || (space && i.pointer.primary_down());
            (i.zoom_delta(), i.pointer.delta(), panning)
        });
        if response.hovered() && zoom != 1.0 {
            if let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
                let old_px = state.cell_px;
                state.cell_px = (old_px * zoom).clamp(MIN_CELL_PX, MAX_CELL_PX);
                let k = state.cell_px / old_px;
                // Keep the chart point under the pointer where it is.
                let content = pos - rect.min;
                state.scroll_to = Some((content * k - (pos - viewport.min)).max(egui::Vec2::ZERO));
            }
        }
        if panning && (response.hovered() || response.dragged()) {
            state.scroll_to = Some((offset - pan_delta).max(egui::Vec2::ZERO));
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            return;
        }

        let pointer = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|p| rect.contains(*p));
        let released = ui.input(|i| i.pointer.primary_released());
        let Some(pos) = pointer else {
            state.hover.clear();
            if released {
                state.bs_start = None;
                state.sel_anchor = None;
                // A shape let go off the chart ends where the pointer
                // last was on it.
                if let (Tool::Shape(shape), Some(anchor)) = (state.tool, state.shape_anchor.take())
                {
                    let shift = ui.input(|i| i.modifiers.shift);
                    if state.draw_shape(shape, anchor, state.shape_end, shift) {
                        state.texture_dirty = true;
                        modified = true;
                    }
                }
            }
            return;
        };
        let local = pos - rect.min;
        let p = (local.x / cw, local.y / ch);
        let at = PointerAt {
            p,
            cell: ((p.0 as usize).min(w - 1), (p.1 as usize).min(h - 1)),
            snap: (
                ((p.0 * 2.0).round().max(0.0) as u32).min(2 * w as u32),
                ((p.1 * 2.0).round().max(0.0) as u32).min(2 * h as u32),
            ),
        };
        let (cx, cy) = at.cell;
        let describe =
            |i: u16| floss(i).map_or("?".to_string(), |f| format!("{} {}", f.symbol, f.label()));
        let chart = &state.chart;
        let (col, row) = (chart.col_number(cx), chart.row_number(cy));
        let place = match chart.craft {
            GridCraft::Knitting => format!("row {row}, st {col}"),
            _ => format!("col {col}, row {row}"),
        };
        let empty = match chart.craft {
            GridCraft::Knitting => "main color",
            GridCraft::Quilt => "background fabric",
            GridCraft::CrossStitch => "unstitched",
            _ => "empty",
        };
        state.hover = match (chart.get(cx, cy), chart.partial(cx, cy)) {
            (Some(i), _) => format!("{place}: {}", describe(i)),
            (None, Some(p)) => {
                let names: Vec<String> = p.flosses().into_iter().map(describe).collect();
                let what = if chart.craft == GridCraft::Quilt {
                    "half-square triangle"
                } else {
                    "part stitches"
                };
                format!("{place}: {what} - {}", names.join(", "))
            }
            (None, None) => format!("{place}: {empty}"),
        };
        if chart.is_done(cx, cy) {
            state.hover.push_str(" (done)");
        }

        // Grid-point cursor and live preview for the line/point tools.
        if matches!(state.tool, Tool::Backstitch | Tool::Knot) {
            let snap_pos = to_screen(half_to_squares(at.snap));
            painter.circle_stroke(
                snap_pos,
                4.0,
                egui::Stroke::new(1.5_f32, Color32::from_rgb(255, 200, 0)),
            );
            if let (Some(start), Some(f)) = (state.bs_start, floss(state.selected as u16)) {
                painter.line_segment(
                    [to_screen(half_to_squares(start)), snap_pos],
                    egui::Stroke::new(bs_width, c32(f.display_rgb()).gamma_multiply(0.7)),
                );
            }
        }

        let input = ui.input(|i| ToolInput {
            primary_down: response.hovered() && i.pointer.primary_down(),
            secondary_down: response.hovered() && i.pointer.secondary_down(),
            primary_pressed: response.hovered() && i.pointer.primary_pressed(),
            primary_released: i.pointer.primary_released(),
            clicked: response.clicked(),
            secondary_clicked: response.secondary_clicked(),
        });
        // Alt+click: eyedropper with any tool.
        if input.clicked && ui.input(|i| i.modifiers.alt) {
            if let Some(i) = floss_at(&state.chart, &at) {
                state.selected = i as usize;
                if state.tool == Tool::Erase {
                    state.tool = Tool::Full;
                }
            }
            return;
        }
        if state.tool == Tool::Mark {
            modified |= mark_input(state, at.cell, &input);
            return;
        }
        if state.tool == Tool::Select {
            // Preview of the piece being pasted, top-left at the pointer.
            if let Some(clip) = &state.pasting {
                let (cx, cy) = at.cell;
                for y in 0..clip.height {
                    for x in 0..clip.width {
                        let filled = clip.cells[y * clip.width + x].or_else(|| {
                            clip.partials
                                .get(&(y, x))
                                .and_then(|p| p.flosses().first().copied())
                        });
                        let Some(f) = filled.and_then(|i| clip.palette.get(i as usize)) else {
                            continue;
                        };
                        let (sx, sy) = ((cx + x) as f32, (cy + y) as f32);
                        painter.rect_filled(
                            egui::Rect::from_min_max(
                                to_screen((sx, sy)),
                                to_screen((sx + 1.0, sy + 1.0)),
                            ),
                            0.0,
                            c32(f.display_rgb()).gamma_multiply(0.75),
                        );
                    }
                }
                let outline = egui::Rect::from_min_max(
                    to_screen((cx as f32, cy as f32)),
                    to_screen(((cx + clip.width) as f32, (cy + clip.height) as f32)),
                );
                painter.rect_stroke(
                    outline,
                    0.0,
                    egui::Stroke::new(1.5_f32, Color32::from_rgb(90, 200, 255)),
                );
            }
            let shift = ui.input(|i| i.modifiers.shift);
            if select_input(state, at.cell, &input, shift) {
                state.texture_dirty = true;
                modified = true;
            }
            return;
        }
        if let Tool::Shape(shape) = state.tool {
            let shift = ui.input(|i| i.modifiers.shift);
            if input.secondary_clicked {
                state.shape_anchor = None;
            }
            if input.primary_pressed {
                state.shape_anchor = Some(at.cell);
            }
            state.shape_end = at.cell;
            if let Some(anchor) = state.shape_anchor {
                if input.primary_released {
                    state.shape_anchor = None;
                    if state.draw_shape(shape, anchor, at.cell, shift) {
                        state.texture_dirty = true;
                        modified = true;
                    }
                } else {
                    let color = c32(stamp_color).gamma_multiply(0.8);
                    for (x, y) in state.shape_preview(shape, anchor, at.cell, shift) {
                        let (fx, fy) = (x as f32, y as f32);
                        painter.rect_filled(
                            egui::Rect::from_min_max(
                                to_screen((fx, fy)),
                                to_screen((fx + 1.0, fy + 1.0)),
                            ),
                            0.0,
                            color,
                        );
                    }
                }
            }
            return;
        }
        let changed = apply_tool_mirrored(state, &at, &input);
        if changed {
            state.texture_dirty = true;
            modified = true;
        }
    });
    state.view_size = scroll.inner_rect.size();

    if modified {
        state.progress = None;
    }
    modified
}

/// Stitching mode: held left button marks the square under the pointer
/// done, held right button unmarks it. Returns whether a mark changed.
fn mark_input(state: &mut CrossStitchState, (x, y): (usize, usize), input: &ToolInput) -> bool {
    let changed = if input.primary_down {
        state.chart.set_done(x, y, true)
    } else if input.secondary_down {
        state.chart.set_done(x, y, false)
    } else {
        false
    };
    if changed {
        state.progress = None;
    }
    changed
}

/// The stitching-mode row: overall progress, and buttons to mark or clear
/// the selected color. Returns whether any marks changed.
fn progress_bar(ui: &mut egui::Ui, state: &mut CrossStitchState) -> bool {
    let mut changed = false;
    let progress = state
        .progress
        .get_or_insert_with(|| state.chart.progress())
        .clone();
    let (_, cells) = state.chart.craft.cell_word();
    ui.horizontal_wrapped(|ui| {
        ui.label("Progress:");
        let pct = progress.fraction() * 100.0;
        ui.add(
            egui::ProgressBar::new(progress.fraction())
                .desired_width(220.0)
                .text(format!(
                    "{} of {} {cells} ({pct:.0}%)",
                    progress.done, progress.total
                )),
        );
        let sel = state.selected as u16;
        if let (Some(f), Some(&(d, t))) = (
            state.chart.palette.get(state.selected),
            progress.per_floss.get(state.selected),
        ) {
            ui.separator();
            ui.label(format!("{}: {d} of {t}", f.label()));
            if ui
                .add_enabled(d < t, egui::Button::new("Mark color done"))
                .on_hover_text("Mark every square using the selected color as done")
                .clicked()
            {
                changed |= state.chart.set_floss_done(sel, true) > 0;
            }
            if ui
                .add_enabled(d > 0, egui::Button::new("Unmark color"))
                .clicked()
            {
                changed |= state.chart.set_floss_done(sel, false) > 0;
            }
        }
        ui.separator();
        if ui
            .add_enabled(progress.done > 0, egui::Button::new("Clear all marks"))
            .on_hover_text("Start over: unmark every square (Undo brings them back)")
            .clicked()
        {
            state.chart.done.clear();
            changed = true;
        }
    });
    if changed {
        state.progress = None;
    }
    changed
}

fn side_panel(ui: &mut egui::Ui, state: &mut CrossStitchState) -> bool {
    let mut modified = false;
    let craft = state.chart.craft;
    let (_, cells) = craft.cell_word();

    // Switching craft keeps the design; colors that don't belong to the
    // new craft's catalogs are re-matched (undo brings them back).
    ui.horizontal(|ui| {
        ui.label("Craft:");
        let mut new_craft = craft;
        egui::ComboBox::from_id_salt("chart_craft")
            .selected_text(craft.label())
            .show_ui(ui, |ui| {
                for g in GridCraft::ALL {
                    ui.selectable_value(&mut new_craft, g, g.label());
                }
            });
        if new_craft != craft {
            let chart = &mut state.chart;
            chart.craft = new_craft;
            if new_craft
                .size_label_xy(chart.fabric.count, chart.fabric.count_y)
                .is_none()
            {
                chart.fabric.count = new_craft.default_per_inch();
                chart.fabric.count_y = new_craft.default_per_inch_y();
            }
            chart.board = new_craft.default_board(chart.fabric.count);
            state.catalog = palette_catalog(chart);
            state.convert = ConvertSettings::for_craft(new_craft);
            state.craft_note = if palette_fits_craft(chart, new_craft) {
                String::new()
            } else {
                chart.rematch_colors(state.catalog);
                match state.catalog {
                    Some(c) => format!("Colors re-matched to {}.", c.display_name()),
                    None => "Colors converted to free colors.".to_string(),
                }
            };
            if !new_craft.has_part_stitches()
                && !(new_craft.has_triangles() && state.tool == Tool::ThreeQuarter)
            {
                state.tool = Tool::Full;
            }
            state.selected = state.selected.min(chart.palette.len().saturating_sub(1));
            state.texture_dirty = true;
            modified = true;
        }
    });
    if !state.craft_note.is_empty() {
        ui.small(&state.craft_note);
    }
    let craft = state.chart.craft;

    ui.separator();
    ui.heading(if craft == GridCraft::CrossStitch {
        "Fabric & size"
    } else {
        "Size"
    });
    ui.horizontal_wrapped(|ui| {
        let mut count = state.chart.fabric.count;
        let mut count_y = state.chart.fabric.count_y;
        if size_ui(ui, "chart_cell_size", craft, &mut count, &mut count_y) {
            state.chart.fabric.count = count;
            state.chart.fabric.count_y = count_y;
            state.texture_dirty = true;
            // A new row gauge changes how many rows keep a picture's
            // proportions.
            if let (Some(a), true) = (state.source_aspect(), craft.has_row_gauge()) {
                let w = state.chart.width;
                state.rerender(w, ((w as f32 * a).round() as usize).max(1));
            }
            // Pixelhobby's plate and pack sizes depend on pixel size.
            if !craft.boards(count).is_empty() && craft == GridCraft::PixelHobby {
                state.chart.board = craft.default_board(count);
            }
            modified = true;
        }
    });
    ui.horizontal(|ui| {
        ui.label(match craft {
            GridCraft::CrossStitch => "Fabric color:",
            GridCraft::Knitting => "Main color (MC):",
            GridCraft::Quilt => "Background fabric:",
            _ => "Background:",
        });
        if egui::color_picker::color_edit_button_srgb(ui, &mut state.chart.fabric.rgb).changed() {
            state.texture_dirty = true;
            modified = true;
        }
    });

    let (mut w, mut h) = (state.chart.width, state.chart.height);
    let aspect = state.source_aspect();
    let mut size_changed = false;
    ui.horizontal(|ui| {
        ui.label("Width:");
        size_changed |= ui
            .add(egui::DragValue::new(&mut w).range(1..=1000))
            .changed();
        ui.label("Height:");
        size_changed |= ui
            .add_enabled(
                aspect.is_none(),
                egui::DragValue::new(&mut h).range(1..=1000),
            )
            .changed();
        ui.label(cells);
    });
    if size_changed {
        if let Some(a) = aspect {
            h = ((w as f32 * a).round() as usize).max(1);
        }
        state.resize(w, h);
        modified = true;
    }
    let (w_in, h_in) = state.chart.finished_size_in();
    ui.label(format!(
        "Finished size: {w_in:.1} x {h_in:.1} in ({:.1} x {:.1} cm)",
        w_in * 2.54,
        h_in * 2.54
    ));

    if craft == GridCraft::Knitting {
        ui.horizontal(|ui| {
            ui.label("Worked:");
            modified |= ui
                .radio_value(&mut state.chart.worked_in_round, false, "Flat")
                .changed();
            modified |= ui
                .radio_value(&mut state.chart.worked_in_round, true, "In the round")
                .changed();
        });
        let warnings =
            abyssal_thread_crossstitch::knit::float_warnings(&state.chart, state.max_float);
        ui.horizontal(|ui| {
            ui.label("Flag floats longer than");
            ui.add(egui::DragValue::new(&mut state.max_float).range(2..=20));
            ui.label("sts");
        });
        if warnings.is_empty() {
            ui.small("\u{2714} No long floats, at most 2 colors per row.");
        } else {
            let word = if state.chart.worked_in_round {
                "Rnd"
            } else {
                "Row"
            };
            let list: Vec<String> = warnings
                .iter()
                .take(12)
                .map(|w| {
                    let mut notes = Vec::new();
                    if w.longest_float > state.max_float {
                        notes.push(format!("{}-st float", w.longest_float));
                    }
                    if w.colors > 2 {
                        notes.push(format!("{} colors", w.colors));
                    }
                    format!("{word} {}: {}", w.row, notes.join(", "))
                })
                .collect();
            ui.colored_label(
                Color32::from_rgb(220, 150, 60),
                format!("\u{26a0} {} row(s) to check for stranded knitting:", warnings.len()),
            )
            .on_hover_text("Long floats snag - trap them every few stitches. Rows with 3+ colors are awkward stranded; consider intarsia or duplicate stitch.");
            ui.small(list.join("\n"));
            if warnings.len() > 12 {
                ui.small(format!(
                    "...and {} more (see the written instructions).",
                    warnings.len() - 12
                ));
            }
        }
    }

    if craft.has_hoop() {
        ui.horizontal(|ui| {
            ui.label("Hoop:");
            egui::ComboBox::from_id_salt("xstitch_hoop")
                .selected_text(format!("{} in", state.hoop_in))
                .show_ui(ui, |ui| {
                    for &d in COMMON_HOOPS_IN {
                        ui.selectable_value(&mut state.hoop_in, d, format!("{d} in"));
                    }
                });
            if state.chart.fits_in_hoop(state.hoop_in) {
                ui.colored_label(Color32::from_rgb(90, 180, 90), "\u{2714} fits");
            } else {
                ui.colored_label(Color32::from_rgb(220, 120, 60), "\u{2718} too big");
            }
        });
        let across = ((state.hoop_in - 2.0 * HOOP_MARGIN_IN) * state.chart.fabric.count).floor();
        ui.small(format!(
            "A {} in hoop shows about {across} squares across at {}-count ({HOOP_MARGIN_IN} in margin).",
            state.hoop_in, state.chart.fabric.count
        ));
        if state.source_image.is_some()
            && ui
                .button("Size design to fit hoop")
                .on_hover_text("Re-renders the picture as large as it can be while still fitting inside the hoop.")
                .clicked()
        {
            state.fit_to_hoop();
            modified = true;
        }
    }

    let boards = craft.boards(state.chart.fabric.count);
    if !boards.is_empty() {
        let word = craft.board_word();
        ui.horizontal(|ui| {
            let mut use_boards = state.chart.board.is_some();
            if ui
                .checkbox(&mut use_boards, format!("Split into {word}s"))
                .changed()
            {
                state.chart.board = use_boards.then(|| (boards[0].width, boards[0].height));
                modified = true;
            }
        });
        if let Some((mut bw, mut bh)) = state.chart.board {
            ui.horizontal(|ui| {
                let mut changed = false;
                egui::ComboBox::from_id_salt("chart_board")
                    .selected_text(format!("{bw} x {bh}"))
                    .show_ui(ui, |ui| {
                        for b in boards {
                            if ui
                                .selectable_label((bw, bh) == (b.width, b.height), b.label)
                                .clicked()
                            {
                                (bw, bh) = (b.width, b.height);
                                changed = true;
                            }
                        }
                    });
                changed |= ui
                    .add(egui::DragValue::new(&mut bw).range(1..=200))
                    .changed();
                ui.label("x");
                changed |= ui
                    .add(egui::DragValue::new(&mut bh).range(1..=200))
                    .changed();
                if changed {
                    state.chart.board = Some((bw, bh));
                    modified = true;
                }
            });
            if let Some((nx, ny)) = state.chart.boards_needed() {
                ui.small(format!(
                    "{} {word}{} ({nx} across x {ny} down) - red lines in the chart.",
                    nx * ny,
                    if nx * ny == 1 { "" } else { "s" }
                ));
            }
        }
    }

    if state.source_image.is_some() {
        ui.separator();
        ui.heading("From picture");
        let mut rerender = false;
        ui.horizontal(|ui| {
            ui.label("Max colors:");
            rerender |= ui
                .add(egui::Slider::new(&mut state.colors, 1..=craft.max_colors()))
                .changed();
        });
        rerender |= convert_settings_ui(ui, "chart_convert_catalog", craft, &mut state.convert);
        if rerender {
            state.catalog = state.convert.catalog;
            let (w, h) = (state.chart.width, state.chart.height);
            state.rerender(w, h);
            modified = true;
        }
        ui.small("Re-rendering replaces hand edits - do touch-ups last.");
    } else {
        ui.horizontal(|ui| {
            catalog_ui(ui, "chart_catalog", craft, &mut state.catalog);
        });
    }
    if !palette_fits_craft(&state.chart, craft)
        && ui
            .button(match state.catalog {
                Some(c) => format!("Re-match all colors to {}", c.display_name()),
                None => "Convert all colors to free colors".to_string(),
            })
            .on_hover_text("Replaces every color with its closest match, merging colors that land on the same one.")
            .clicked()
    {
        state.chart.rematch_colors(state.catalog);
        state.selected = state.selected.min(state.chart.palette.len().saturating_sub(1));
        state.texture_dirty = true;
        modified = true;
    }

    ui.separator();
    ui.heading("Clean up");
    ui.horizontal(|ui| {
        ui.label("Merge specks smaller than");
        ui.add(egui::DragValue::new(&mut state.cleanup_min).range(2..=20));
        ui.label(cells);
    });
    if ui
        .button("Clean up confetti")
        .on_hover_text("Recolors small isolated patches (lone cells, tiny holes) to whatever surrounds them. Undo if you don't like the result.")
        .clicked()
    {
        let n = state.chart.remove_confetti(state.cleanup_min);
        state.cleanup_result = format!("{n} cell{} changed", if n == 1 { "" } else { "s" });
        if n > 0 {
            state.texture_dirty = true;
            modified = true;
        }
    }
    if !state.cleanup_result.is_empty() {
        ui.small(&state.cleanup_result);
    }

    ui.separator();
    ui.heading(if craft == GridCraft::CrossStitch {
        "Floss"
    } else {
        "Colors"
    });
    let usage = state.chart.usage();
    let mut remove = None;
    let mut replace = None;
    let mut merge = None;
    let selected_label = state.chart.palette.get(state.selected).map(|f| f.label());
    let catalog = state.catalog;
    let marking = state.tool == Tool::Mark;
    let per_floss = if marking {
        state
            .progress
            .get_or_insert_with(|| state.chart.progress())
            .per_floss
            .clone()
    } else {
        Vec::new()
    };
    for (i, f) in state.chart.palette.clone().iter().enumerate() {
        let resp = ui
            .horizontal(|ui| {
                let r = swatch(ui, f, 20.0, i == state.selected);
                let hover = match usage.get(i) {
                    Some(u) if craft.has_part_stitches() => usage_summary(u),
                    Some(u) => format!("{} {cells}", u.full),
                    None => String::new(),
                };
                ui.label(f.label()).on_hover_text(hover);
                if let Some(&(d, t)) = per_floss.get(i) {
                    if t > 0 && d == t {
                        ui.weak("\u{2714} done");
                    } else {
                        ui.weak(format!("{d}/{t}"));
                    }
                }
                r
            })
            .inner;
        if resp.clicked() {
            state.selected = i;
            if matches!(state.tool, Tool::Erase) {
                state.tool = Tool::Full;
            }
        }
        resp.context_menu(|ui| {
            ui.label(f.label());
            if craft.has_part_stitches() {
                ui.horizontal(|ui| {
                    ui.label("Strands:");
                    let mut strands = f.strands;
                    if ui
                        .add(egui::DragValue::new(&mut strands).range(1..=6))
                        .changed()
                    {
                        state.chart.palette[i].strands = strands;
                        modified = true;
                    }
                    ui.label("Backstitch strands:");
                    let mut bs = f.bs_strands;
                    if ui.add(egui::DragValue::new(&mut bs).range(1..=6)).changed() {
                        state.chart.palette[i].bs_strands = bs;
                        modified = true;
                    }
                });
                ui.separator();
                match &f.blend {
                    Some(b) => {
                        ui.label(format!("Blended with {}", b.label()));
                        if ui.button("Remove blend").clicked() {
                            state.chart.palette[i].blend = None;
                            state.texture_dirty = true;
                            modified = true;
                            ui.close_menu();
                        }
                    }
                    None => {
                        ui.horizontal(|ui| {
                            ui.label("Blend with:");
                            ui.add(
                                egui::TextEdit::singleline(&mut state.blend_code)
                                    .hint_text("e.g. 3865 or Anchor 403")
                                    .desired_width(120.0),
                            );
                        });
                        let found = find_thread(&state.blend_code, catalog.unwrap_or(Catalog::Dmc));
                        match found {
                            Some(t) => {
                                if ui
                                    .button(format!("Blend with {} {} {}", t.brand, t.code, t.name))
                                    .clicked()
                                {
                                    state.chart.palette[i].blend =
                                        Some(BlendThread::from_thread(t));
                                    state.texture_dirty = true;
                                    modified = true;
                                    ui.close_menu();
                                }
                            }
                            None if !state.blend_code.trim().is_empty() => {
                                ui.weak("No such thread");
                            }
                            None => {}
                        }
                    }
                }
                ui.separator();
            }
            match &selected_label {
                Some(target) if i != state.selected => {
                    if ui
                        .button(format!("Replace with {target}"))
                        .on_hover_text("Restitch everything in this color with the selected color. This color stays in the list, unused.")
                        .clicked()
                    {
                        replace = Some(i);
                        ui.close_menu();
                    }
                    if ui
                        .button(format!("Merge into {target}"))
                        .on_hover_text("Replace with the selected color, then remove this color from the list.")
                        .clicked()
                    {
                        merge = Some(i);
                        ui.close_menu();
                    }
                }
                _ => {
                    ui.weak("To replace this color, select another one first.");
                }
            }
            ui.separator();
            if ui.button("Remove (empties every cell using it)").clicked() {
                remove = Some(i);
                ui.close_menu();
            }
        });
    }
    if state.chart.palette.is_empty() {
        ui.label("No colors yet - add one below.");
    } else if craft.has_part_stitches() {
        ui.small("Click to select. Right-click for strands, blends, replace or remove.");
    } else {
        ui.small("Click to select. Right-click to replace or remove.");
    }
    if let Some(i) = replace {
        state.chart.replace_floss(i, state.selected);
        state.texture_dirty = true;
        modified = true;
    }
    if let Some(i) = merge {
        state.selected = state.chart.merge_floss(i, state.selected);
        state.texture_dirty = true;
        modified = true;
    }
    if let Some(i) = remove {
        state.chart.remove_floss(i);
        state.selected = state
            .selected
            .min(state.chart.palette.len().saturating_sub(1));
        state.texture_dirty = true;
        modified = true;
    }

    let add_label = if craft == GridCraft::CrossStitch {
        "Add floss"
    } else {
        "Add color"
    };
    ui.collapsing(add_label, |ui| {
        let mut picked = None;
        match state.catalog {
            None => {
                ui.horizontal(|ui| {
                    egui::color_picker::color_edit_button_srgb(ui, &mut state.free_color);
                    if ui.button("Add this color").clicked() {
                        picked = Some(Floss::free(state.free_color, ' '));
                    }
                });
            }
            Some(cat) => {
                ui.horizontal(|ui| {
                    ui.label("Closest to:");
                    egui::color_picker::color_edit_button_srgb(ui, &mut state.suggest_color);
                });
                ui.horizontal_wrapped(|ui| {
                    for t in cat.nearest_n(state.suggest_color, 8) {
                        let f = Floss::from_thread(t, ' ');
                        if swatch(ui, &f, 22.0, false)
                            .on_hover_text(f.label())
                            .clicked()
                        {
                            picked = Some(f);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(format!("Search {}:", cat.display_name()));
                    ui.text_edit_singleline(&mut state.floss_query);
                });
                egui::ScrollArea::vertical()
                    .id_salt("floss_search")
                    .max_height(180.0)
                    .show(ui, |ui| {
                        for t in cat.search(&state.floss_query).into_iter().take(200) {
                            let f = Floss::from_thread(t, ' ');
                            let already = state.chart.palette.iter().any(|p| p.same_thread(&f));
                            ui.horizontal(|ui| {
                                let (rect, _) = ui.allocate_exact_size(
                                    egui::vec2(16.0, 16.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().rect_filled(rect, 2.0, c32(f.rgb));
                                if ui
                                    .add_enabled(
                                        !already,
                                        egui::Button::new(f.label()).frame(false),
                                    )
                                    .clicked()
                                {
                                    picked = Some(f.clone());
                                }
                            });
                        }
                    });
            }
        }
        if let Some(f) = picked {
            let symbol = state.chart.next_symbol();
            state.selected = state.chart.add_floss(Floss { symbol, ..f }) as usize;
            if matches!(state.tool, Tool::Erase) {
                state.tool = Tool::Full;
            }
            modified = true;
        }
    });

    if let Some(mut text) = match craft {
        GridCraft::Knitting => Some(abyssal_thread_crossstitch::knit::instructions(
            &state.chart,
            state.max_float,
        )),
        GridCraft::Quilt => Some(abyssal_thread_crossstitch::quilt::instructions(
            &state.chart,
        )),
        _ => None,
    } {
        ui.separator();
        let title = if craft == GridCraft::Quilt {
            "Cutting & assembly"
        } else {
            "Written instructions"
        };
        ui.collapsing(title, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("chart_instructions")
                .max_height(240.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut text)
                            .font(egui::TextStyle::Monospace)
                            .desired_width(f32::INFINITY)
                            .interactive(false),
                    );
                });
            if ui.button("Copy").clicked() {
                ui.output_mut(|o| o.copied_text = text.clone());
            }
        });
    }

    ui.separator();
    ui.collapsing("Export image (PNG)", |ui| {
        ui.horizontal(|ui| {
            ui.label("Pixels per cell:");
            ui.add(egui::DragValue::new(&mut state.png_scale).range(1..=40));
            ui.checkbox(&mut state.png_grid, "Grid lines");
        });
        if craft == GridCraft::PixelArt {
            ui.small("1 pixel per cell gives the pixel art itself; empty cells are transparent.");
        }
        if ui.button("Save PNG...").clicked() {
            let name = state
                .chart
                .name
                .clone()
                .unwrap_or_else(|| "chart".to_string());
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("PNG image", &["png"])
                .set_file_name(format!("{name}.png"))
                .save_file()
            {
                state.png_result =
                    match render_image(&state.chart, state.png_scale, state.png_grid).save(&path) {
                        Ok(()) => format!("Saved {}", path.display()),
                        Err(e) => format!("Couldn't save: {e}"),
                    };
            }
        }
        if !state.png_result.is_empty() {
            ui.small(&state.png_result);
        }
    });
    modified
}

/// Materials tab: design summary, the color key, and the shopping list,
/// worded for the chart's craft.
pub fn show_materials(ui: &mut egui::Ui, chart: &Chart) {
    let craft = chart.craft;
    let (_, cells) = craft.cell_word();
    for line in abyssal_thread_crossstitch::export::info_lines(chart) {
        ui.label(line);
    }
    ui.separator();

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.heading("Key");
        egui::Grid::new("materials_key")
            .striped(true)
            .num_columns(4)
            .show(ui, |ui| {
                if craft.has_part_stitches() {
                    for h in ["", "Floss", "Strands", "Used for"] {
                        ui.strong(h);
                    }
                    ui.end_row();
                    for (f, u) in chart.palette.iter().zip(chart.usage()) {
                        swatch(ui, f, 20.0, false);
                        ui.label(f.label());
                        let strands = if f.blend.is_some() {
                            format!("{} each", f.strands)
                        } else {
                            f.strands.to_string()
                        };
                        ui.label(if u.backstitch_squares > 0.0 {
                            format!("{strands} (backstitch {})", f.bs_strands)
                        } else {
                            strands
                        });
                        ui.label(usage_summary(&u));
                        ui.end_row();
                    }
                } else {
                    for h in ["", "Color", cells] {
                        ui.strong(h);
                    }
                    ui.end_row();
                    for (f, u) in chart.palette.iter().zip(chart.usage()) {
                        swatch(ui, f, 20.0, false);
                        ui.label(f.label());
                        ui.label(u.full.to_string());
                        ui.end_row();
                    }
                }
            });
        ui.add_space(8.0);
        ui.heading("Shopping list");
        let list = chart.shopping_list();
        let mut total = 0;
        egui::Grid::new("materials_shopping")
            .striped(true)
            .num_columns(3)
            .show(ui, |ui| {
                for item in &list {
                    total += item.buy;
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 2.0, c32(item.rgb));
                    ui.label(&item.label);
                    let buy = item.buy_text();
                    ui.label(if buy.is_empty() { format!("{} {cells}", item.used) } else { buy });
                    ui.end_row();
                }
            });
        ui.separator();
        if craft == GridCraft::CrossStitch {
            ui.label(format!(
                "Total: {total} skeins. Estimates assume about 1,800 full crosses per skein at 14-count with 2 strands (part stitches, backstitch and knots scaled from that) - round up if unsure."
            ));
        } else if let Some(p) = craft.packaging(chart.fabric.count) {
            ui.label(format!(
                "Total: {total} packs, assuming one {}{} - pack sizes vary by seller.",
                p.unit,
                if p.spare > 0.0 { format!(" and {:.0}% spare", p.spare * 100.0) } else { String::new() }
            ));
        }
        show_instructions(ui, chart);
    });
    if ui.button("Copy shopping list").clicked() {
        ui.output_mut(|o| {
            o.copied_text = abyssal_thread_crossstitch::export::materials_text(chart)
        });
    }
}

/// Knitting's written row instructions / a quilt's cutting list and
/// assembly, under the Materials tab's lists.
fn show_instructions(ui: &mut egui::Ui, chart: &Chart) {
    let Some(mut text) = abyssal_thread_crossstitch::export::instructions_text(chart) else {
        return;
    };
    ui.add_space(8.0);
    ui.heading(if chart.craft == GridCraft::Quilt {
        "Cutting & assembly"
    } else {
        "Written instructions"
    });
    ui.add(
        egui::TextEdit::multiline(&mut text)
            .font(egui::TextStyle::Monospace)
            .desired_width(f32::INFINITY)
            .interactive(false),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_thread_crossstitch::threads::find_dmc;

    fn state() -> CrossStitchState {
        let mut c = Chart::new(4, 4);
        c.add_floss(Floss::from_thread(find_dmc("310").unwrap(), 'X'));
        c.add_floss(Floss::from_thread(find_dmc("666").unwrap(), 'O'));
        CrossStitchState::new(c)
    }

    fn at(x: f32, y: f32) -> PointerAt {
        PointerAt {
            p: (x, y),
            cell: (x as usize, y as usize),
            snap: ((x * 2.0).round() as u32, (y * 2.0).round() as u32),
        }
    }

    fn input() -> ToolInput {
        ToolInput {
            primary_down: false,
            secondary_down: false,
            primary_pressed: false,
            primary_released: false,
            clicked: false,
            secondary_clicked: false,
        }
    }

    fn press() -> ToolInput {
        ToolInput {
            primary_down: true,
            clicked: true,
            ..input()
        }
    }

    fn drag(s: &mut CrossStitchState, from: (usize, usize), to: (usize, usize)) {
        let pressed = ToolInput {
            primary_pressed: true,
            ..press()
        };
        select_input(s, from, &pressed, false);
        select_input(s, to, &press(), false);
        let released = ToolInput {
            primary_released: true,
            ..input()
        };
        select_input(s, to, &released, false);
    }

    /// The whole copy / cut / paste flow (one test, since the clipboard
    /// is shared and tests run in parallel).
    #[test]
    fn select_copy_cut_and_paste() {
        let mut s = state();
        s.chart.set(0, 0, Some(0));
        s.chart.set(1, 0, Some(1));
        s.tool = Tool::Select;
        drag(&mut s, (1, 0), (0, 0));
        assert_eq!(
            s.selection,
            Some(Region {
                x: 0,
                y: 0,
                width: 2,
                height: 1
            })
        );
        assert_eq!(s.sel_anchor, None);

        assert!(
            !run_command(&mut s, EditCommand::Copy),
            "copy changes nothing"
        );
        assert!(run_command(&mut s, EditCommand::Cut));
        assert_eq!(s.chart.get(0, 0), None);
        assert_eq!(s.chart.get(1, 0), None);

        run_command(&mut s, EditCommand::Paste);
        assert!(s.pasting.is_some());
        // Shift+click places and keeps pasting; a plain click places and stops.
        assert!(select_input(&mut s, (2, 2), &press(), true));
        assert!(s.pasting.is_some());
        assert!(select_input(&mut s, (0, 3), &press(), false));
        assert!(s.pasting.is_none());
        assert_eq!((s.chart.get(2, 2), s.chart.get(3, 2)), (Some(0), Some(1)));
        assert_eq!((s.chart.get(0, 3), s.chart.get(1, 3)), (Some(0), Some(1)));
        assert_eq!(
            s.selection,
            Some(Region {
                x: 0,
                y: 3,
                width: 2,
                height: 1
            })
        );

        // Pasting hanging off the right edge keeps what fits.
        run_command(&mut s, EditCommand::Paste);
        select_input(&mut s, (3, 0), &press(), false);
        assert_eq!(s.chart.get(3, 0), Some(0));
        assert_eq!(s.selection.map(|r| r.width), Some(1));

        // Copying an empty area leaves the clipboard alone.
        s.selection = Some(Region {
            x: 0,
            y: 1,
            width: 1,
            height: 1,
        });
        run_command(&mut s, EditCommand::Copy);
        assert_eq!(clipboard().map(|c| c.width), Some(2));
    }

    #[test]
    fn flip_and_rotate_work_in_place_on_the_selection() {
        let mut s = state();
        s.chart.set(0, 0, Some(0));
        s.chart.set(1, 0, Some(1));
        s.selection = Some(Region {
            x: 0,
            y: 0,
            width: 2,
            height: 1,
        });
        assert!(run_command(&mut s, EditCommand::FlipHorizontal));
        assert_eq!((s.chart.get(0, 0), s.chart.get(1, 0)), (Some(1), Some(0)));
        assert!(run_command(&mut s, EditCommand::Rotate));
        assert_eq!(
            s.selection,
            Some(Region {
                x: 0,
                y: 0,
                width: 1,
                height: 2
            })
        );
        assert_eq!((s.chart.get(0, 0), s.chart.get(0, 1)), (Some(1), Some(0)));
        assert_eq!(s.chart.get(1, 0), None);
    }

    #[test]
    fn rotating_near_the_edge_keeps_the_selection_on_the_chart() {
        let mut s = state(); // 4 x 4
        s.selection = Some(Region {
            x: 1,
            y: 2,
            width: 3,
            height: 2,
        });
        run_command(&mut s, EditCommand::Rotate); // becomes 2 wide, 3 tall
        assert_eq!(
            s.selection,
            Some(Region {
                x: 1,
                y: 2,
                width: 2,
                height: 2
            })
        );
    }

    #[test]
    fn select_all_delete_and_deselect() {
        let mut s = state();
        s.chart.set(3, 3, Some(1));
        run_command(&mut s, EditCommand::SelectAll);
        assert_eq!(s.tool, Tool::Select);
        assert!(run_command(&mut s, EditCommand::Delete));
        assert!(s.chart.cells.iter().all(Option::is_none));
        assert!(
            !run_command(&mut s, EditCommand::Delete),
            "nothing left to delete"
        );
        run_command(&mut s, EditCommand::Deselect);
        assert_eq!(s.selection, None);
        // Right-click also clears it.
        s.selection = Some(Region {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
        });
        let right = ToolInput {
            secondary_clicked: true,
            ..input()
        };
        select_input(&mut s, (0, 0), &right, false);
        assert_eq!(s.selection, None);
    }

    #[test]
    fn mirror_left_right_repeats_full_stitches_on_the_other_side() {
        let mut s = state();
        s.mirror_x = true;
        s.selected = 1;
        assert!(apply_tool_mirrored(&mut s, &at(0.5, 2.5), &press()));
        assert_eq!(s.chart.get(0, 2), Some(1));
        assert_eq!(s.chart.get(3, 2), Some(1));
        assert_eq!(s.chart.cells.iter().flatten().count(), 2);
    }

    #[test]
    fn mirror_both_ways_fills_four_corners() {
        let mut s = state();
        (s.mirror_x, s.mirror_y) = (true, true);
        apply_tool_mirrored(&mut s, &at(0.5, 0.5), &press());
        for (x, y) in [(0, 0), (3, 0), (0, 3), (3, 3)] {
            assert_eq!(s.chart.get(x, y), Some(0), "({x},{y})");
        }
        assert_eq!(s.chart.cells.iter().flatten().count(), 4);
    }

    #[test]
    fn mirrored_half_stitches_lean_the_other_way() {
        let mut s = state();
        s.mirror_x = true;
        s.tool = Tool::Half(Diagonal::Slash);
        apply_tool_mirrored(&mut s, &at(0.5, 0.5), &press());
        assert!(matches!(
            s.chart.partial(0, 0),
            Some(Partial::Half {
                diagonal: Diagonal::Slash,
                ..
            })
        ));
        assert!(matches!(
            s.chart.partial(3, 0),
            Some(Partial::Half {
                diagonal: Diagonal::Backslash,
                ..
            })
        ));
        assert_eq!(s.tool, Tool::Half(Diagonal::Slash), "tool is restored");
    }

    #[test]
    fn mirrored_three_quarters_and_knots_land_in_mirrored_spots() {
        let mut s = state();
        s.mirror_x = true;
        s.tool = Tool::ThreeQuarter;
        // Near the top-left corner of (0,0) -> top-right of (3,0).
        apply_tool_mirrored(&mut s, &at(0.2, 0.1), &press());
        assert_eq!(
            s.chart.partial(3, 0),
            Some(&Partial::Split {
                diagonal: Diagonal::Backslash,
                first: None,
                second: Some(0),
            })
        );
        s.tool = Tool::Knot;
        apply_tool_mirrored(&mut s, &at(1.0, 1.0), &press());
        let mut spots: Vec<_> = s.chart.knots.iter().map(|k| k.at).collect();
        spots.sort();
        assert_eq!(spots, vec![(2, 2), (6, 2)]);
    }

    #[test]
    fn the_center_column_is_not_drawn_twice() {
        let mut c = Chart::new(5, 1);
        c.add_floss(Floss::from_thread(find_dmc("310").unwrap(), 'X'));
        let mut s = CrossStitchState::new(c);
        s.mirror_x = true;
        s.tool = Tool::Half(Diagonal::Slash);
        apply_tool_mirrored(&mut s, &at(2.5, 0.5), &press());
        // Mirroring onto itself would have flipped it to `\`.
        assert!(matches!(
            s.chart.partial(2, 0),
            Some(Partial::Half {
                diagonal: Diagonal::Slash,
                ..
            })
        ));
    }

    #[test]
    fn eyedropper_selects_the_color_and_returns_to_the_previous_tool() {
        let mut s = state();
        s.chart.set(2, 1, Some(1));
        s.mirror_x = true;
        s.tool_before_pick = Tool::Full;
        s.tool = Tool::Pick;
        s.selected = 0;
        assert!(!apply_tool_mirrored(&mut s, &at(2.5, 1.5), &press()));
        assert_eq!(s.selected, 1);
        assert_eq!(s.tool, Tool::Full);
        // Picking didn't paint the mirrored square.
        assert_eq!(s.chart.get(1, 1), None);
    }

    #[test]
    fn eyedropper_picks_the_triangle_under_the_pointer() {
        let mut s = state();
        s.chart.set_partial(
            0,
            0,
            Partial::Split {
                diagonal: Diagonal::Slash,
                first: Some(0),
                second: Some(1),
            },
        );
        assert_eq!(floss_at(&s.chart, &at(0.1, 0.1)), Some(0));
        assert_eq!(floss_at(&s.chart, &at(0.9, 0.9)), Some(1));
        assert_eq!(floss_at(&s.chart, &at(2.5, 2.5)), None);
    }

    #[test]
    fn three_quarter_fills_the_triangle_of_the_nearest_corner() {
        let mut s = state();
        s.tool = Tool::ThreeQuarter;
        // Top-left corner of square (1,1) -> "/" split, first triangle.
        assert!(apply_tool(&mut s, &at(1.2, 1.1), &press()));
        assert_eq!(
            s.chart.partial(1, 1),
            Some(&Partial::Split {
                diagonal: Diagonal::Slash,
                first: Some(0),
                second: None
            })
        );
        // Opposite corner in another floss keeps the first triangle.
        s.selected = 1;
        assert!(apply_tool(&mut s, &at(1.9, 1.9), &press()));
        assert_eq!(
            s.chart.partial(1, 1),
            Some(&Partial::Split {
                diagonal: Diagonal::Slash,
                first: Some(0),
                second: Some(1)
            })
        );
        // Same again changes nothing.
        assert!(!apply_tool(&mut s, &at(1.9, 1.9), &press()));
        // A corner on the other diagonal starts a fresh "\" split.
        assert!(apply_tool(&mut s, &at(1.9, 1.1), &press()));
        assert_eq!(
            s.chart.partial(1, 1),
            Some(&Partial::Split {
                diagonal: Diagonal::Backslash,
                first: None,
                second: Some(1)
            })
        );
    }

    #[test]
    fn quarter_half_and_full_replace_each_other_and_right_click_clears() {
        let mut s = state();
        s.tool = Tool::Quarter;
        apply_tool(&mut s, &at(0.9, 0.9), &press());
        apply_tool(&mut s, &at(0.1, 0.1), &press());
        assert_eq!(
            s.chart.partial(0, 0),
            Some(&Partial::Quarters([Some(0), None, None, Some(0)]))
        );
        s.tool = Tool::Half(Diagonal::Backslash);
        apply_tool(&mut s, &at(0.5, 0.5), &press());
        assert_eq!(
            s.chart.partial(0, 0),
            Some(&Partial::Half {
                diagonal: Diagonal::Backslash,
                floss: 0
            })
        );
        s.tool = Tool::Full;
        apply_tool(&mut s, &at(0.5, 0.5), &press());
        assert_eq!((s.chart.get(0, 0), s.chart.partial(0, 0)), (Some(0), None));
        let right = ToolInput {
            secondary_down: true,
            ..input()
        };
        assert!(apply_tool(&mut s, &at(0.5, 0.5), &right));
        assert!(!s.chart.is_stitched(0, 0));
    }

    #[test]
    fn backstitch_is_drawn_from_press_to_release_and_right_click_removes_it() {
        let mut s = state();
        s.tool = Tool::Backstitch;
        let pressed = ToolInput {
            primary_pressed: true,
            primary_down: true,
            ..input()
        };
        assert!(!apply_tool(&mut s, &at(0.0, 0.0), &pressed));
        let released = ToolInput {
            primary_released: true,
            ..input()
        };
        assert!(apply_tool(&mut s, &at(2.5, 1.0), &released));
        assert_eq!(
            s.chart.backstitches,
            vec![Backstitch {
                from: (0, 0),
                to: (5, 2),
                floss: 0
            }]
        );
        // Redrawing the same line backwards doesn't duplicate it.
        apply_tool(&mut s, &at(2.5, 1.0), &pressed);
        assert!(!apply_tool(&mut s, &at(0.0, 0.0), &released));
        // A click without moving adds nothing.
        apply_tool(&mut s, &at(3.0, 3.0), &pressed);
        assert!(!apply_tool(&mut s, &at(3.0, 3.0), &released));
        let right = ToolInput {
            secondary_clicked: true,
            ..input()
        };
        assert!(
            apply_tool(&mut s, &at(1.25, 0.55), &right),
            "near the line's midpoint"
        );
        assert!(s.chart.backstitches.is_empty());
    }

    #[test]
    fn knots_snap_to_grid_points_and_recolor_in_place() {
        let mut s = state();
        s.tool = Tool::Knot;
        assert!(apply_tool(&mut s, &at(1.4, 1.6), &press()));
        assert_eq!(
            s.chart.knots,
            vec![Knot {
                at: (3, 3),
                floss: 0
            }]
        );
        assert!(
            !apply_tool(&mut s, &at(1.5, 1.5), &press()),
            "same knot again"
        );
        s.selected = 1;
        assert!(apply_tool(&mut s, &at(1.5, 1.5), &press()));
        assert_eq!(
            s.chart.knots,
            vec![Knot {
                at: (3, 3),
                floss: 1
            }]
        );
        s.tool = Tool::Erase;
        let drag = ToolInput {
            primary_down: true,
            ..input()
        };
        assert!(apply_tool(&mut s, &at(1.6, 1.4), &drag));
        assert!(s.chart.knots.is_empty());
    }

    #[test]
    fn every_grid_craft_converts_a_picture_with_its_own_catalog_and_board() {
        let mut img = image::RgbImage::from_pixel(30, 30, image::Rgb([250, 250, 250]));
        for y in 10..20 {
            for x in 10..20 {
                img.put_pixel(x, y, image::Rgb([200, 30, 40]));
            }
        }
        for craft in GridCraft::ALL {
            let fabric = Fabric {
                count: craft.default_per_inch(),
                ..Fabric::default()
            };
            let chart = chart_from_image(&img, 4, fabric, ConvertSettings::for_craft(craft), craft);
            assert_eq!(chart.craft, craft);
            assert_eq!(
                chart.board,
                craft.default_board(chart.fabric.count),
                "{craft:?}"
            );
            assert!(
                palette_fits_craft(&chart, craft),
                "{craft:?}: {:?}",
                chart.palette
            );
            assert_eq!(
                palette_catalog(&chart),
                craft.default_catalog(),
                "{craft:?}"
            );
            let red = chart.get(15, 15).expect("motif is filled");
            let rgb = chart.palette[red as usize].rgb;
            assert!(
                rgb[0] as i32 > rgb[1] as i32 + 60,
                "{craft:?}: red matched to {rgb:?}"
            );
            if craft.default_skip_background() {
                assert_eq!(chart.get(0, 0), None, "{craft:?}");
            } else {
                assert!(chart.get(0, 0).is_some(), "{craft:?}");
            }
        }
    }

    #[test]
    fn switching_catalog_is_detected_as_a_mismatch() {
        let mut c = Chart::new_for(GridCraft::FuseBeads);
        c.add_floss(Floss::from_thread(find_dmc("310").unwrap(), 'X'));
        assert!(!palette_fits_craft(&c, GridCraft::FuseBeads));
        assert!(palette_fits_craft(&c, GridCraft::CrossStitch));
        c.rematch_colors(Some(Catalog::Hama));
        assert!(palette_fits_craft(&c, GridCraft::FuseBeads));
        assert_eq!(palette_catalog(&c), Some(Catalog::Hama));
    }

    #[test]
    fn png_render_scales_cells_and_is_transparent_only_for_pixel_art() {
        let mut c = Chart::new_for(GridCraft::PixelArt);
        c.crop_or_pad(2, 1);
        c.add_floss(Floss::free([10, 20, 30], 'X'));
        c.set(0, 0, Some(0));
        let img = render_image(&c, 3, false);
        assert_eq!(img.dimensions(), (6, 3));
        assert_eq!(img.get_pixel(2, 2).0, [10, 20, 30, 255]);
        assert_eq!(
            img.get_pixel(3, 0).0[3],
            0,
            "empty pixel-art cell is transparent"
        );
        c.craft = GridCraft::FuseBeads;
        let img = render_image(&c, 1, false);
        assert_eq!(
            img.get_pixel(1, 0).0,
            [255, 255, 255, 255],
            "background color"
        );
        let gridded = render_image(&c, 4, true);
        assert_eq!(gridded.get_pixel(0, 0).0[3], 90, "grid line");
    }

    #[test]
    fn knit_charts_keep_picture_proportions_with_more_rows() {
        // A square picture on DK gauge (22 sts x 30 rows / 4 in) needs
        // 30/22 as many rows as stitches to stay square.
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            100,
            100,
            image::Rgb([200, 0, 0]),
        ));
        let mut chart = Chart::new_for(GridCraft::Knitting);
        chart.crop_or_pad(22, 22);
        let mut s = CrossStitchState::from_import(
            chart,
            img,
            2,
            ResizeFilter::Nearest,
            ConvertSettings::for_craft(GridCraft::Knitting),
        );
        let a = s.source_aspect().unwrap();
        assert!((a - 30.0 / 22.0).abs() < 1e-4, "{a}");
        s.resize(22, (22.0 * a).round() as usize);
        assert_eq!((s.chart.width, s.chart.height), (22, 30));
        let (w, h) = s.chart.finished_size_in();
        assert!(
            (w - h).abs() < 0.01,
            "finished shape stays square: {w} x {h}"
        );
        // PNG rows are proportionally shorter too.
        let img = render_image(&s.chart, 10, false);
        assert_eq!(img.dimensions(), (220, 30 * 7));
    }

    #[test]
    fn quilt_triangles_use_the_three_quarter_tool() {
        let mut c = Chart::new_for(GridCraft::Quilt);
        c.add_floss(Floss::free([200, 0, 0], 'X'));
        let mut s = CrossStitchState::new(c);
        s.tool = Tool::ThreeQuarter;
        assert!(apply_tool(&mut s, &at(0.1, 0.9), &press()));
        assert_eq!(
            s.chart.partial(0, 0),
            Some(&Partial::Split {
                diagonal: Diagonal::Backslash,
                first: Some(0),
                second: None
            })
        );
        let text = abyssal_thread_crossstitch::quilt::instructions(&s.chart);
        assert!(text.contains("Row 1: X\\BG BG"), "{text}");
    }

    #[test]
    fn an_empty_palette_can_only_erase() {
        let mut s = CrossStitchState::new(Chart::new(2, 2));
        for tool in [
            Tool::Full,
            Tool::ThreeQuarter,
            Tool::Quarter,
            Tool::Knot,
            Tool::Fill,
        ] {
            s.tool = tool;
            assert!(!apply_tool(&mut s, &at(0.5, 0.5), &press()), "{tool:?}");
        }
    }

    #[test]
    fn mark_tool_marks_and_unmarks_stitched_squares_only() {
        let mut s = state();
        s.chart.set(0, 0, Some(0));
        s.tool = Tool::Mark;
        let held = ToolInput {
            primary_down: true,
            ..input()
        };
        assert!(mark_input(&mut s, (0, 0), &held));
        assert!(!mark_input(&mut s, (0, 0), &held), "already done");
        assert!(!mark_input(&mut s, (1, 1), &held), "nothing stitched there");
        assert_eq!(s.chart.progress().done, 1);
        let right = ToolInput {
            secondary_down: true,
            ..input()
        };
        assert!(mark_input(&mut s, (0, 0), &right));
        assert!(s.chart.done.is_empty());
    }

    #[test]
    fn drawing_over_a_finished_square_unmarks_it() {
        let mut s = state();
        s.chart.set(2, 2, Some(0));
        s.chart.set_done(2, 2, true);
        s.tool = Tool::Erase;
        apply_tool(&mut s, &at(2.5, 2.5), &press());
        assert!(!s.chart.is_done(2, 2));
    }

    #[test]
    fn shapes_draw_full_stitches_with_mirroring() {
        let mut s = state();
        s.selected = 1;
        assert!(s.draw_shape(Shape::Line, (0, 0), (3, 3), false));
        for i in 0..4 {
            assert_eq!(s.chart.get(i, i), Some(1));
        }
        assert_eq!(s.chart.get(1, 0), None);
        assert!(
            !s.draw_shape(Shape::Line, (0, 0), (3, 3), false),
            "no change twice"
        );

        let mut s = state();
        s.mirror_x = true;
        s.shape_filled = true;
        s.draw_shape(Shape::Rectangle, (0, 0), (0, 1), false);
        let filled: Vec<_> = (0..4)
            .flat_map(|y| (0..4).map(move |x| (x, y)))
            .filter(|&(x, y)| s.chart.get(x, y).is_some())
            .collect();
        assert_eq!(filled, vec![(0, 0), (3, 0), (0, 1), (3, 1)]);
    }

    #[test]
    fn text_paste_keeps_what_is_under_the_gaps() {
        let mut s = state();
        s.chart.set(1, 0, Some(1));
        s.selected = 0;
        let mask = crate::gui::text_stamp::Mask {
            width: 2,
            height: 1,
            cells: vec![true, false],
        };
        s.start_text_paste(&mask);
        assert_eq!(s.tool, Tool::Select);
        let clip = s.pasting.clone().expect("pasting");
        assert!(s.chart.paste(&clip, 0, 0));
        assert_eq!(s.chart.get(0, 0), Some(0));
        assert_eq!(s.chart.get(1, 0), Some(1), "gap leaves the stitch alone");
    }
}
