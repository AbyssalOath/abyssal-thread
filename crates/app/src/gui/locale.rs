//! Regional display preferences: crochet terms (US or UK names for the
//! same stitches) and units (inches or centimeters). Both only change
//! what's shown - patterns, files and the DSL keep US abbreviations and
//! inches internally, so switching never changes a pattern.
//!
//! They're app-wide display settings read from many screens (grid editor,
//! import dialogs, PDFs), so they live in process-wide atomics set from
//! `Settings` rather than being threaded through every function.

use abyssal_thread_core::CrochetTerms;
use eframe::egui;
use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicBool, Ordering};

static METRIC: AtomicBool = AtomicBool::new(false);
static UK_TERMS: AtomicBool = AtomicBool::new(false);

/// Centimeters per inch.
pub const CM_PER_IN: f32 = 2.54;
/// A gauge per 4 in, as a gauge per 10 cm (4 in = 10.16 cm).
const PER_10CM_PER_4IN: f32 = 10.0 / (4.0 * CM_PER_IN);

pub fn metric() -> bool {
    METRIC.load(Ordering::Relaxed)
}

pub fn set_metric(on: bool) {
    METRIC.store(on, Ordering::Relaxed);
}

pub fn terms() -> CrochetTerms {
    if UK_TERMS.load(Ordering::Relaxed) {
        CrochetTerms::Uk
    } else {
        CrochetTerms::Us
    }
}

pub fn set_terms(terms: CrochetTerms) {
    UK_TERMS.store(terms == CrochetTerms::Uk, Ordering::Relaxed);
}

/// "per 4 inches" or "per 10 cm", for gauge labels.
pub fn gauge_span() -> &'static str {
    if metric() {
        "per 10 cm"
    } else {
        "per 4 inches"
    }
}

/// "inches" or "cm", for length labels.
pub fn length_unit() -> &'static str {
    if metric() {
        "cm"
    } else {
        "inches"
    }
}

/// An inch length as "12.5 in" or "31.8 cm".
pub fn length(inches: f32) -> String {
    if metric() {
        format!("{:.1} cm", inches * CM_PER_IN)
    } else {
        format!("{inches:.1} in")
    }
}

/// "12.5 in x 8.0 in" or "31.8 cm x 20.3 cm".
pub fn size(width_in: f32, height_in: f32) -> String {
    format!("{} x {}", length(width_in), length(height_in))
}

/// Edits a gauge stored as stitches (or rows) per 4 in, shown per 10 cm
/// when metric. The returned response is the drag field's.
pub fn gauge_value(ui: &mut egui::Ui, per_4in: &mut f32) -> egui::Response {
    if !metric() {
        return ui.add(egui::DragValue::new(per_4in).range(1.0..=200.0).speed(0.1));
    }
    let mut v = *per_4in * PER_10CM_PER_4IN;
    let resp = ui.add(
        egui::DragValue::new(&mut v)
            .range(1.0..=200.0)
            .speed(0.1)
            .max_decimals(1),
    );
    if resp.changed() {
        *per_4in = v / PER_10CM_PER_4IN;
    }
    resp
}

/// Edits a length stored in inches (`range` in inches), shown in cm when
/// metric.
pub fn length_value(
    ui: &mut egui::Ui,
    inches: &mut f32,
    range: RangeInclusive<f32>,
) -> egui::Response {
    if !metric() {
        return ui.add(egui::DragValue::new(inches).range(range).speed(0.1));
    }
    let mut cm = *inches * CM_PER_IN;
    let resp = ui.add(
        egui::DragValue::new(&mut cm)
            .range(*range.start() * CM_PER_IN..=*range.end() * CM_PER_IN)
            .speed(0.25)
            .max_decimals(1),
    );
    if resp.changed() {
        *inches = cm / CM_PER_IN;
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gauge_conversion_matches_4in_to_10cm() {
        // 4 in is 10.16 cm, so 20 sts per 4 in is about 19.7 per 10 cm.
        assert!((20.0 * PER_10CM_PER_4IN - 19.685).abs() < 0.01);
    }
}
