//! The editors' Text tool: type a word, pick a bundled font and a size in
//! rows, and get a cell mask to place on the chart with the normal paste
//! preview (click to place, Shift+click places another).
//!
//! The text is drawn `SUPERSAMPLE` times larger than the target and each
//! cell is filled when enough of its block is ink, which keeps small
//! lettering much cleaner than drawing at one pixel per cell.

use crate::gui::fonts::FONT_FAMILIES;
use ab_glyph::{FontArc, PxScale};
use eframe::egui;
use image::{GrayImage, Luma};
use imageproc::drawing::{draw_text_mut, text_size};

const SUPERSAMPLE: u32 = 8;
const MAX_ROWS: u32 = 60;
const MAX_CHARS: usize = 200;

/// A rectangle of on/off cells, row-major, cropped to the ink.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mask {
    pub width: usize,
    pub height: usize,
    pub cells: Vec<bool>,
}

impl Mask {
    pub fn get(&self, x: usize, y: usize) -> bool {
        self.cells[y * self.width + x]
    }
}

/// `text` (one line per `\n`, each centered) as cells, with each line
/// `rows` cells tall from ascender to descender. `weight` (0.1-0.9) is
/// how much of a cell must be ink for it to count: lower is bolder.
/// `None` when there's nothing to draw.
pub fn render_mask(text: &str, font: &FontArc, rows: u32, weight: f32) -> Option<Mask> {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.is_empty())
        .collect();
    if lines.is_empty() || rows == 0 {
        return None;
    }
    let size = (rows.min(MAX_ROWS) * SUPERSAMPLE) as f32;
    let scale = PxScale::from(size);
    let line_h = size.round() as u32;
    let widths: Vec<u32> = lines.iter().map(|l| text_size(scale, font, l).0).collect();
    let max_w = widths.iter().copied().max().unwrap_or(0).max(1);
    // Pad a cell on each side so italics and overhangs aren't clipped,
    // and round up to whole cells.
    let pad = SUPERSAMPLE * 2;
    let canvas_w = (max_w + 2 * pad).div_ceil(SUPERSAMPLE) * SUPERSAMPLE;
    let canvas_h = (line_h * lines.len() as u32 + 2 * pad).div_ceil(SUPERSAMPLE) * SUPERSAMPLE;
    let mut img = GrayImage::new(canvas_w, canvas_h);
    for (i, (line, w)) in lines.iter().zip(&widths).enumerate() {
        let x = ((canvas_w - w) / 2) as i32;
        let y = (pad + i as u32 * line_h) as i32;
        draw_text_mut(&mut img, Luma([255]), x, y, scale, font, line);
    }

    let (cw, ch) = (
        (canvas_w / SUPERSAMPLE) as usize,
        (canvas_h / SUPERSAMPLE) as usize,
    );
    let threshold = (weight.clamp(0.05, 0.95) * 255.0 * (SUPERSAMPLE * SUPERSAMPLE) as f32) as u32;
    let mut full = vec![false; cw * ch];
    for cy in 0..ch {
        for cx in 0..cw {
            let mut sum = 0u32;
            for py in 0..SUPERSAMPLE {
                for px in 0..SUPERSAMPLE {
                    sum += img
                        .get_pixel(cx as u32 * SUPERSAMPLE + px, cy as u32 * SUPERSAMPLE + py)
                        .0[0] as u32;
                }
            }
            full[cy * cw + cx] = sum > threshold;
        }
    }

    // Crop to the ink.
    let ink = |x: usize, y: usize| full[y * cw + x];
    let xs: Vec<usize> = (0..cw).filter(|&x| (0..ch).any(|y| ink(x, y))).collect();
    let ys: Vec<usize> = (0..ch).filter(|&y| (0..cw).any(|x| ink(x, y))).collect();
    let (&x0, &x1, &y0, &y1) = (xs.first()?, xs.last()?, ys.first()?, ys.last()?);
    let (width, height) = (x1 - x0 + 1, y1 - y0 + 1);
    let mut cells = Vec::with_capacity(width * height);
    for y in y0..=y1 {
        for x in x0..=x1 {
            cells.push(ink(x, y));
        }
    }
    Some(Mask {
        width,
        height,
        cells,
    })
}

/// The Text tool's window and settings, one per editor.
pub struct TextStamp {
    pub open: bool,
    text: String,
    family: usize,
    bold: bool,
    italic: bool,
    rows: u32,
    weight: f32,
    font: Option<FontArc>,
    font_key: Option<(usize, bool, bool)>,
    preview: Option<Mask>,
    preview_key: Option<(String, usize, bool, bool, u32, u32)>,
}

impl Default for TextStamp {
    fn default() -> Self {
        TextStamp {
            open: false,
            text: "Hello".to_string(),
            family: 0,
            bold: true,
            italic: false,
            rows: 9,
            weight: 0.45,
            font: None,
            font_key: None,
            preview: None,
            preview_key: None,
        }
    }
}

impl TextStamp {
    fn refresh(&mut self) {
        let fk = (self.family, self.bold, self.italic);
        if self.font_key != Some(fk) {
            let family = &FONT_FAMILIES[self.family.min(FONT_FAMILIES.len() - 1)];
            self.font = FontArc::try_from_slice(family.bytes_for(self.bold, self.italic)).ok();
            self.font_key = Some(fk);
            self.preview_key = None;
        }
        let key = (
            self.text.clone(),
            self.family,
            self.bold,
            self.italic,
            self.rows,
            (self.weight * 100.0).round() as u32,
        );
        if self.preview_key.as_ref() != Some(&key) {
            self.preview = self
                .font
                .as_ref()
                .and_then(|f| render_mask(&self.text, f, self.rows, self.weight));
            self.preview_key = Some(key);
        }
    }

    /// Shows the window when open. Returns the mask when the person
    /// clicks "Place on chart"; the window closes then.
    pub fn show(&mut self, ctx: &egui::Context, color: [u8; 3]) -> Option<Mask> {
        if !self.open {
            return None;
        }
        let mut open = self.open;
        let mut placed = None;
        egui::Window::new("Add text")
            .open(&mut open)
            .resizable(true)
            .default_width(420.0)
            .show(ctx, |ui| {
                ui.label("Text (one line per row of lettering):");
                let edit = egui::TextEdit::multiline(&mut self.text)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .char_limit(MAX_CHARS);
                ui.add(edit);
                ui.horizontal(|ui| {
                    ui.label("Font:");
                    egui::ComboBox::from_id_salt("text_stamp_font")
                        .selected_text(FONT_FAMILIES[self.family].name)
                        .show_ui(ui, |ui| {
                            for (i, f) in FONT_FAMILIES.iter().enumerate() {
                                ui.selectable_value(&mut self.family, i, f.name);
                            }
                        });
                    ui.checkbox(&mut self.bold, "Bold");
                    ui.checkbox(&mut self.italic, "Italic");
                });
                ui.horizontal(|ui| {
                    ui.label("Line height:");
                    ui.add(egui::Slider::new(&mut self.rows, 4..=MAX_ROWS).suffix(" squares"));
                });
                ui.horizontal(|ui| {
                    ui.label("Thickness:");
                    // Shown as thickness: a lower ink threshold is bolder.
                    let mut thick = 1.0 - self.weight;
                    if ui
                        .add(egui::Slider::new(&mut thick, 0.2..=0.8).show_value(false))
                        .on_hover_text("How much of a square must be covered by the letter to fill it.")
                        .changed()
                    {
                        self.weight = 1.0 - thick;
                    }
                });
                self.refresh();
                match &self.preview {
                    Some(mask) => {
                        ui.label(format!(
                            "{} x {} squares",
                            mask.width, mask.height
                        ));
                        draw_preview(ui, mask, color);
                        if ui
                            .button("Place on chart")
                            .on_hover_text("Then click the chart where the top-left corner goes. Shift+click places it again; right-click or Esc stops.")
                            .clicked()
                        {
                            placed = Some(mask.clone());
                        }
                    }
                    None => {
                        ui.weak("Type some text to see it here.");
                    }
                }
            });
        self.open = open && placed.is_none();
        placed
    }
}

fn draw_preview(ui: &mut egui::Ui, mask: &Mask, [r, g, b]: [u8; 3]) {
    let avail = ui.available_width().max(100.0);
    let cell = (avail / mask.width as f32).clamp(1.0, 10.0);
    let size = egui::vec2(mask.width as f32 * cell, mask.height as f32 * cell);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, egui::Color32::WHITE);
    let ink = egui::Color32::from_rgb(r, g, b);
    for y in 0..mask.height {
        for x in 0..mask.width {
            if mask.get(x, y) {
                let min = rect.min + egui::vec2(x as f32 * cell, y as f32 * cell);
                painter.rect_filled(
                    egui::Rect::from_min_size(min, egui::vec2(cell, cell)),
                    0.0,
                    ink,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn font() -> FontArc {
        FontArc::try_from_slice(FONT_FAMILIES[0].bytes_for(true, false)).expect("bundled font")
    }

    #[test]
    fn renders_cropped_text_that_scales_with_rows() {
        let small = render_mask("HI", &font(), 8, 0.45).expect("ink");
        let big = render_mask("HI", &font(), 16, 0.45).expect("ink");
        assert!(small.height <= 8, "capitals fit within the line height");
        assert!(big.height > small.height && big.width > small.width);
        // Cropped: the first and last rows and columns all have ink.
        let m = &small;
        assert!((0..m.width).any(|x| m.get(x, 0)));
        assert!((0..m.width).any(|x| m.get(x, m.height - 1)));
        assert!((0..m.height).any(|y| m.get(0, y)));
        assert!((0..m.height).any(|y| m.get(m.width - 1, y)));
        // "H" has a hole between its posts: not every cell is filled.
        assert!(m.cells.iter().any(|&c| !c));
    }

    #[test]
    fn two_lines_are_taller_and_blank_text_is_nothing() {
        let one = render_mask("AB", &font(), 10, 0.45).expect("ink");
        let two = render_mask("AB\nAB", &font(), 10, 0.45).expect("ink");
        assert!(two.height > one.height + 5);
        assert!(render_mask("  \n", &font(), 10, 0.45).is_none());
    }

    #[test]
    fn lower_threshold_fills_more_cells() {
        let count = |w| {
            render_mask("Wo", &font(), 12, w)
                .expect("ink")
                .cells
                .iter()
                .filter(|&&c| c)
                .count()
        };
        assert!(count(0.2) > count(0.7));
    }
}
