//! Image -> crochet colorwork grid import.
//!
//! Two independent steps, matching how Stitch Fiddle's "convert picture"
//! flow works (and deliberately fixing the pain point of being stuck with
//! whatever size auto-detect picked):
//!   1. `resize_exact`/`resize_preserving_aspect` - pick the exact output
//!      stitch grid dimensions. Width and height are independent by
//!      default (no forced aspect ratio); "lock aspect" is a UI choice
//!      layered on top, not the library default.
//!   2. `quantize` - reduce to a small palette via k-means, so the result
//!      is a handful of solid colors (one yarn per color) rather than a
//!      noisy photo-realistic gradient.
//!
//! The output `ColorGrid` is a flat rectangular grid worked in rows (see
//! the doc comment on `ColorGrid` in `abyssal-thread-core` for why this is a
//! separate data model from `StitchGraph`).

use abyssal_thread_core::ColorGrid;
use image::{imageops::FilterType, DynamicImage, RgbImage};
use std::path::Path;

pub fn load_image(path: &Path) -> anyhow::Result<DynamicImage> {
    Ok(image::open(path)?)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeFilter {
    /// Blocky/crisp - good for logos, text, hard-edged graphics (like the
    /// "MERCI POUR LE VENIN" text example: no anti-aliasing haze at small sizes).
    Nearest,
    /// Smoothly blended - better for photos.
    Smooth,
}

impl ResizeFilter {
    fn to_image_filter(self) -> FilterType {
        match self {
            ResizeFilter::Nearest => FilterType::Nearest,
            ResizeFilter::Smooth => FilterType::Triangle,
        }
    }
}

/// Resamples to an EXACT `width` x `height` stitch grid. Always produces
/// precisely the requested dimensions - this is the direct fix for "these
/// are the dimensions that make it clear but I don't want it that big":
/// pick any width/height you want and re-run, independent of the source
/// image's proportions or resolution.
pub fn resize_exact(img: &DynamicImage, width: u32, height: u32, filter: ResizeFilter) -> RgbImage {
    img.resize_exact(width.max(1), height.max(1), filter.to_image_filter())
        .to_rgb8()
}

/// Like `resize_exact`, but derives the omitted dimension from the source
/// image's aspect ratio - used when a "lock aspect" toggle is on and the
/// user only dragged one of the two size sliders.
pub fn resize_preserving_aspect(
    img: &DynamicImage,
    width: Option<u32>,
    height: Option<u32>,
    filter: ResizeFilter,
) -> RgbImage {
    // Clamped to at least 1 before any division below - a genuinely
    // degenerate (0-width or 0-height) source image would otherwise divide
    // by zero, producing NaN/infinity that Rust's saturating float-to-int
    // cast turns into `u32::MAX` rather than panicking, which is worse: a
    // silent attempt to resize to several billion pixels wide/tall (a
    // hang or OOM) instead of a fast, clear failure. `image::open` on a
    // real file essentially never returns 0x0, but "essentially never"
    // isn't "never" for a value driven by untrusted file contents.
    let (src_w, src_h) = (img.width().max(1) as f32, img.height().max(1) as f32);
    let (w, h) = match (width, height) {
        (Some(w), None) => (w, ((w as f32) * src_h / src_w).round().max(1.0) as u32),
        (None, Some(h)) => (((h as f32) * src_w / src_h).round().max(1.0) as u32, h),
        (Some(w), Some(h)) => (w, h),
        (None, None) => (src_w.max(1.0) as u32, src_h.max(1.0) as u32),
    };
    resize_exact(img, w, h, filter)
}

/// Reduces `img` to at most `k` colors via a small fixed-iteration k-means
/// pass. No extra quantization dependency - target grids are small (tens of
/// thousands of pixels at most), so a handful of iterations is instant.
/// Centroids are seeded from evenly spaced pixels (not random), so the same
/// input always reproduces the same palette.
pub fn quantize(img: &RgbImage, k: usize) -> ColorGrid {
    quantize_dithered(img, k, Dither::None)
}

/// How colors in between the palette's are drawn after quantizing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Dither {
    /// Every pixel takes its nearest palette color (flat areas).
    #[default]
    None,
    /// Error diffusion: in-between shades become a fine mix of the two
    /// nearest colors. Best for photos, gradients and skin tones.
    FloydSteinberg,
    /// A regular 4x4 pattern of the nearest colors - tidier to stitch than
    /// error diffusion.
    Ordered,
}

/// `quantize`, then redraws the picture with `dither` using the palette
/// k-means found.
pub fn quantize_dithered(img: &RgbImage, k: usize, dither: Dither) -> ColorGrid {
    let (width, height) = (img.width() as usize, img.height() as usize);
    let pixels: Vec<[f32; 3]> = img
        .pixels()
        .map(|p| [p[0] as f32, p[1] as f32, p[2] as f32])
        .collect();

    if pixels.is_empty() {
        return ColorGrid {
            width,
            height,
            cells: Vec::new(),
        };
    }
    let k = k.clamp(1, pixels.len());

    let mut centroids = farthest_point_seed(&pixels, k);
    let mut assignments = vec![0usize; pixels.len()];

    const ITERATIONS: usize = 12;
    for _ in 0..ITERATIONS {
        for (i, p) in pixels.iter().enumerate() {
            let mut best = 0;
            let mut best_dist = f32::MAX;
            for (c_idx, c) in centroids.iter().enumerate() {
                let d = dist2(*p, *c);
                if d < best_dist {
                    best_dist = d;
                    best = c_idx;
                }
            }
            assignments[i] = best;
        }

        let mut sums = vec![[0.0f32; 3]; k];
        let mut counts = vec![0u32; k];
        for (p, &a) in pixels.iter().zip(&assignments) {
            sums[a][0] += p[0];
            sums[a][1] += p[1];
            sums[a][2] += p[2];
            counts[a] += 1;
        }
        for c_idx in 0..k {
            if counts[c_idx] > 0 {
                let n = counts[c_idx] as f32;
                centroids[c_idx] = [sums[c_idx][0] / n, sums[c_idx][1] / n, sums[c_idx][2] / n];
            }
        }
    }

    let palette: Vec<[u8; 3]> = centroids
        .iter()
        .map(|c| [c[0].round() as u8, c[1].round() as u8, c[2].round() as u8])
        .collect();
    let cells = match dither {
        Dither::None => assignments.iter().map(|&a| palette[a]).collect(),
        Dither::FloydSteinberg => floyd_steinberg(&pixels, width, height, &palette),
        Dither::Ordered => ordered(&pixels, width, &palette),
    };

    ColorGrid {
        width,
        height,
        cells,
    }
}

/// Reduces `img` to exactly two colors by literal luminance threshold,
/// rather than `quantize`'s k-means clustering - this is the "fill
/// threshold" a filet-crochet chart needs: a pixel becomes `block_color`
/// once its luminance crosses `cutoff`, so dragging the slider visibly
/// grows/shrinks the filled region instead of re-clustering into whatever
/// colors happen to dominate. `invert` swaps which side of the cutoff is
/// "filled," for source images with a light motif on a dark background.
pub fn threshold(
    img: &RgbImage,
    cutoff: u8,
    invert: bool,
    block_color: [u8; 3],
    space_color: [u8; 3],
) -> ColorGrid {
    let (width, height) = (img.width() as usize, img.height() as usize);
    let cells = img
        .pixels()
        .map(|p| {
            // ITU-R BT.601 luma weights - the standard "perceived
            // brightness" approximation, so e.g. pure blue doesn't read as
            // brighter than pure red at the same threshold value.
            let luma = 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32;
            let filled = luma <= cutoff as f32;
            if filled != invert {
                block_color
            } else {
                space_color
            }
        })
        .collect();
    ColorGrid {
        width,
        height,
        cells,
    }
}

fn nearest(p: [f32; 3], palette: &[[u8; 3]]) -> [u8; 3] {
    let to_f = |c: [u8; 3]| [c[0] as f32, c[1] as f32, c[2] as f32];
    palette
        .iter()
        .copied()
        .min_by(|a, b| dist2(p, to_f(*a)).total_cmp(&dist2(p, to_f(*b))))
        .unwrap_or([0, 0, 0])
}

/// Serpentine Floyd-Steinberg error diffusion onto `palette`.
fn floyd_steinberg(
    pixels: &[[f32; 3]],
    width: usize,
    height: usize,
    palette: &[[u8; 3]],
) -> Vec<[u8; 3]> {
    let mut buf = pixels.to_vec();
    let mut out = vec![[0u8; 3]; pixels.len()];
    for y in 0..height {
        let rtl = y % 2 == 1;
        for i in 0..width {
            let x = if rtl { width - 1 - i } else { i };
            let idx = y * width + x;
            let old = buf[idx].map(|v| v.clamp(0.0, 255.0));
            let new = nearest(old, palette);
            out[idx] = new;
            let err = [
                old[0] - new[0] as f32,
                old[1] - new[1] as f32,
                old[2] - new[2] as f32,
            ];
            let fwd: isize = if rtl { -1 } else { 1 };
            let mut spread = |dx: isize, dy: usize, w: f32| {
                let nx = x as isize + dx;
                let ny = y + dy;
                if nx >= 0 && (nx as usize) < width && ny < height {
                    let t = &mut buf[ny * width + nx as usize];
                    for c in 0..3 {
                        t[c] += err[c] * w;
                    }
                }
            };
            spread(fwd, 0, 7.0 / 16.0);
            spread(-fwd, 1, 3.0 / 16.0);
            spread(0, 1, 5.0 / 16.0);
            spread(fwd, 1, 1.0 / 16.0);
        }
    }
    out
}

/// 4x4 Bayer ordered dithering onto `palette`, nudging each pixel by up
/// to half the typical gap between palette colors.
fn ordered(pixels: &[[f32; 3]], width: usize, palette: &[[u8; 3]]) -> Vec<[u8; 3]> {
    const BAYER: [[f32; 4]; 4] = [
        [0.0, 8.0, 2.0, 10.0],
        [12.0, 4.0, 14.0, 6.0],
        [3.0, 11.0, 1.0, 9.0],
        [15.0, 7.0, 13.0, 5.0],
    ];
    let to_f = |c: [u8; 3]| [c[0] as f32, c[1] as f32, c[2] as f32];
    // Typical distance from a palette color to its nearest neighbor.
    let mut gaps: Vec<f32> = palette
        .iter()
        .enumerate()
        .filter_map(|(i, &a)| {
            palette
                .iter()
                .enumerate()
                .filter(|&(j, _)| j != i)
                .map(|(_, &b)| dist2(to_f(a), to_f(b)).sqrt())
                .min_by(f32::total_cmp)
        })
        .collect();
    gaps.sort_by(f32::total_cmp);
    let gap = gaps
        .get(gaps.len() / 2)
        .copied()
        .unwrap_or(64.0)
        .clamp(16.0, 128.0);
    pixels
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let (x, y) = (i % width, i / width);
            let offset = (BAYER[y % 4][x % 4] + 0.5) / 16.0 - 0.5;
            let nudged = p.map(|v| v + offset * gap);
            nearest(nudged, palette)
        })
        .collect()
}

/// Part of the picture to trim away before converting, as fractions of
/// its width/height from each edge.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Crop {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// Picture adjustments applied before resizing: a crop, then brightness,
/// contrast and saturation, each from -100 to 100 (0 = unchanged).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Adjustments {
    pub crop: Crop,
    pub brightness: i32,
    pub contrast: i32,
    pub saturation: i32,
}

impl Adjustments {
    pub fn is_identity(&self) -> bool {
        *self == Adjustments::default()
    }
}

/// `img` with `adj` applied. Keeps transparency.
pub fn adjust(img: &DynamicImage, adj: &Adjustments) -> DynamicImage {
    let (w, h) = (img.width(), img.height());
    let c = adj.crop;
    let frac = |f: f32| f.clamp(0.0, 0.49);
    let x0 = (frac(c.left) * w as f32).round() as u32;
    let y0 = (frac(c.top) * h as f32).round() as u32;
    let x1 = w.saturating_sub((frac(c.right) * w as f32).round() as u32);
    let y1 = h.saturating_sub((frac(c.bottom) * h as f32).round() as u32);
    let cropped = if (x0, y0, x1, y1) == (0, 0, w, h) {
        img.clone()
    } else {
        img.crop_imm(
            x0,
            y0,
            x1.saturating_sub(x0).max(1),
            y1.saturating_sub(y0).max(1),
        )
    };
    if adj.brightness == 0 && adj.contrast == 0 && adj.saturation == 0 {
        return cropped;
    }
    let brightness = adj.brightness.clamp(-100, 100) as f32 * 2.55;
    // The usual contrast curve, on a -255..255 scale.
    let c = adj.contrast.clamp(-100, 100) as f32 * 2.55;
    let contrast = (259.0 * (c + 255.0)) / (255.0 * (259.0 - c));
    let saturation = 1.0 + adj.saturation.clamp(-100, 100) as f32 / 100.0;
    let mut rgba = cropped.to_rgba8();
    for p in rgba.pixels_mut() {
        let mut v = [p[0] as f32, p[1] as f32, p[2] as f32];
        let luma = 0.299 * v[0] + 0.587 * v[1] + 0.114 * v[2];
        for ch in &mut v {
            *ch = luma + (*ch - luma) * saturation;
            *ch = (*ch - 128.0) * contrast + 128.0 + brightness;
        }
        p[0] = v[0].clamp(0.0, 255.0).round() as u8;
        p[1] = v[1].clamp(0.0, 255.0).round() as u8;
        p[2] = v[2].clamp(0.0, 255.0).round() as u8;
    }
    DynamicImage::ImageRgba8(rgba)
}

fn dist2(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
}

/// Deterministic farthest-point ("greedy max-min") seeding: start from the
/// first pixel, then repeatedly add whichever remaining pixel is farthest
/// from every centroid chosen so far. Unlike naive evenly-spaced-index
/// seeding, this reliably finds small/rare color regions (e.g. a few dozen
/// red text pixels on a mostly-black background) instead of every seed
/// landing in the dominant color and never recovering - a real issue we hit
/// testing against a two-tone text image where naive seeding silently
/// dropped the accent color once k > 2.
fn farthest_point_seed(pixels: &[[f32; 3]], k: usize) -> Vec<[f32; 3]> {
    let mut centroids = Vec::with_capacity(k);
    centroids.push(pixels[0]);
    let mut min_dist: Vec<f32> = pixels.iter().map(|p| dist2(*p, centroids[0])).collect();

    while centroids.len() < k {
        let (farthest_idx, _) = min_dist
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
            .expect("pixels is non-empty");
        let new_centroid = pixels[farthest_idx];
        centroids.push(new_centroid);
        for (i, p) in pixels.iter().enumerate() {
            let d = dist2(*p, new_centroid);
            if d < min_dist[i] {
                min_dist[i] = d;
            }
        }
    }
    centroids
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_image(w: u32, h: u32, color: [u8; 3]) -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_pixel(w, h, image::Rgb(color)))
    }

    #[test]
    fn threshold_splits_dark_and_light_halves_into_block_and_space() {
        let mut img = RgbImage::from_pixel(4, 1, image::Rgb([250, 250, 250]));
        img.put_pixel(0, 0, image::Rgb([10, 10, 10]));
        img.put_pixel(1, 0, image::Rgb([10, 10, 10]));
        let grid = threshold(&img, 128, false, [0, 0, 0], [255, 255, 255]);
        assert_eq!(grid.get(0, 0), [0, 0, 0]);
        assert_eq!(grid.get(1, 0), [0, 0, 0]);
        assert_eq!(grid.get(2, 0), [255, 255, 255]);
        assert_eq!(grid.get(3, 0), [255, 255, 255]);
    }

    #[test]
    fn threshold_invert_swaps_which_side_is_filled() {
        let img = RgbImage::from_pixel(2, 1, image::Rgb([10, 10, 10]));
        let normal = threshold(&img, 128, false, [0, 0, 0], [255, 255, 255]);
        let inverted = threshold(&img, 128, true, [0, 0, 0], [255, 255, 255]);
        assert_eq!(normal.get(0, 0), [0, 0, 0]);
        assert_eq!(inverted.get(0, 0), [255, 255, 255]);
    }

    #[test]
    fn resize_exact_always_hits_the_requested_dimensions() {
        let img = solid_image(200, 90, [10, 20, 30]);
        let resized = resize_exact(&img, 40, 15, ResizeFilter::Nearest);
        assert_eq!((resized.width(), resized.height()), (40, 15));
    }

    #[test]
    fn resize_preserving_aspect_derives_missing_dimension() {
        let img = solid_image(200, 100, [0, 0, 0]); // 2:1 aspect
        let resized = resize_preserving_aspect(&img, Some(40), None, ResizeFilter::Nearest);
        assert_eq!((resized.width(), resized.height()), (40, 20));
    }

    #[test]
    fn resize_preserving_aspect_handles_a_degenerate_zero_size_source() {
        // A 0x0 source would otherwise divide by zero deriving the missing
        // dimension, producing NaN/infinity that Rust's saturating
        // float-to-int cast turns into `u32::MAX` - this should stay
        // small and finite instead of trying to resize to billions of
        // pixels wide.
        let img = solid_image(0, 0, [0, 0, 0]);
        let resized = resize_preserving_aspect(&img, Some(40), None, ResizeFilter::Nearest);
        assert_eq!(resized.width(), 40);
        assert!(
            resized.height() < 1000,
            "expected a small derived height, got {}",
            resized.height()
        );
    }

    #[test]
    fn quantize_handles_an_empty_image_without_panicking() {
        let img = solid_image(0, 0, [0, 0, 0]).to_rgb8();
        let grid = quantize(&img, 4);
        assert_eq!((grid.width, grid.height), (0, 0));
    }

    #[test]
    fn quantize_a_two_color_image_recovers_both_colors() {
        let mut img = RgbImage::from_pixel(10, 10, image::Rgb([250, 250, 250]));
        for y in 4..6 {
            for x in 0..10 {
                img.put_pixel(x, y, image::Rgb([200, 30, 30]));
            }
        }
        let grid = quantize(&img, 2);
        assert_eq!(grid.width, 10);
        assert_eq!(grid.height, 10);
        assert_eq!(grid.palette().len(), 2);
        // A stripe pixel should end up much closer to red than to white.
        let stripe_color = grid.get(0, 4);
        assert!(stripe_color[0] as i32 > stripe_color[1] as i32 + 50);
    }

    #[test]
    fn quantize_recovers_a_rare_color_on_a_dominant_background() {
        // Regression test: mostly-black image with a small red accent
        // region (~2% of pixels), asking for 3 colors. Naive evenly-spaced
        // seeding missed the red entirely here; farthest-point seeding
        // should find it.
        let mut img = RgbImage::from_pixel(60, 32, image::Rgb([5, 5, 5]));
        for y in 14..18 {
            for x in 10..40 {
                img.put_pixel(x, y, image::Rgb([180, 40, 40]));
            }
        }
        let grid = quantize(&img, 3);
        let has_reddish = grid
            .palette()
            .iter()
            .any(|c| c[0] as i32 > c[1] as i32 + 60);
        assert!(
            has_reddish,
            "expected a reddish color in palette, got {:?}",
            grid.palette()
        );
    }

    fn gradient(w: u32) -> RgbImage {
        RgbImage::from_fn(w, 8, |x, _| {
            let v = (x * 255 / (w - 1)) as u8;
            image::Rgb([v, v, v])
        })
    }

    #[test]
    fn dithering_keeps_the_palette_and_mixes_in_between_shades() {
        let img = gradient(64);
        let flat = quantize_dithered(&img, 2, Dither::None);
        for dither in [Dither::FloydSteinberg, Dither::Ordered] {
            let d = quantize_dithered(&img, 2, dither);
            let mut pal = d.palette();
            pal.sort();
            let mut flat_pal = flat.palette();
            flat_pal.sort();
            assert_eq!(pal, flat_pal, "{dither:?} uses only the k-means colors");
            // Flat: one switch from dark to light per row. Dithered: the
            // middle of the gradient alternates.
            let switches = |g: &ColorGrid| {
                (1..g.width)
                    .filter(|&x| g.get(x, 4) != g.get(x - 1, 4))
                    .count()
            };
            assert_eq!(switches(&flat), 1);
            assert!(switches(&d) > 4, "{dither:?}");
        }
    }

    #[test]
    fn dithered_average_tracks_the_original_brightness() {
        // A flat mid-grey between black and white dithers to roughly half
        // light cells.
        let mut img = RgbImage::from_pixel(32, 32, image::Rgb([128, 128, 128]));
        img.put_pixel(0, 0, image::Rgb([0, 0, 0]));
        img.put_pixel(1, 0, image::Rgb([255, 255, 255]));
        let g = quantize_dithered(&img, 3, Dither::FloydSteinberg);
        let mean: f32 = g.cells.iter().map(|c| c[0] as f32).sum::<f32>() / g.cells.len() as f32;
        assert!((mean - 128.0).abs() < 12.0, "mean {mean}");
    }

    #[test]
    fn identity_adjustments_change_nothing() {
        let img = DynamicImage::ImageRgb8(gradient(10));
        assert!(Adjustments::default().is_identity());
        let out = adjust(&img, &Adjustments::default());
        assert_eq!(out.to_rgb8(), img.to_rgb8());
    }

    #[test]
    fn crop_trims_each_edge() {
        let img = solid_image(100, 50, [10, 20, 30]);
        let adj = Adjustments {
            crop: Crop {
                left: 0.1,
                top: 0.2,
                right: 0.3,
                bottom: 0.0,
            },
            ..Default::default()
        };
        let out = adjust(&img, &adj);
        assert_eq!((out.width(), out.height()), (60, 40));
    }

    #[test]
    fn brightness_contrast_and_saturation_move_colors_the_right_way() {
        let px = |adj: Adjustments| {
            let img = solid_image(1, 1, [150, 100, 100]);
            adjust(&img, &adj).to_rgb8().get_pixel(0, 0).0
        };
        let base = [150u8, 100, 100];
        let brighter = px(Adjustments {
            brightness: 20,
            ..Default::default()
        });
        assert!(brighter.iter().zip(base).all(|(a, b)| *a > b));
        let more_contrast = px(Adjustments {
            contrast: 50,
            ..Default::default()
        });
        assert!(more_contrast[0] > 150 && more_contrast[1] < 100);
        let grey = px(Adjustments {
            saturation: -100,
            ..Default::default()
        });
        assert!(grey[0] == grey[1] && grey[1] == grey[2], "{grey:?}");
        let vivid = px(Adjustments {
            saturation: 50,
            ..Default::default()
        });
        assert!(vivid[0] - vivid[1] > 50);
    }
}
