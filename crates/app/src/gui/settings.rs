//! Preferences remembered between launches (through eframe's own storage,
//! a small RON file in the per-user config directory): print settings,
//! the crochet gauge, and recently opened files. eframe also restores the
//! window's size and position on its own.
//!
//! Every field has a default and unknown or missing fields are ignored
//! (`#[serde(default)]`), so a settings file from an older or newer
//! version still loads rather than resetting everything.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// eframe storage key.
pub const KEY: &str = "abyssal-thread-settings";

/// How many recent files to remember.
pub const RECENT_LIMIT: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Paper {
    Letter,
    A4,
}

impl Paper {
    pub fn page_size(self) -> crate::print::PageSize {
        match self {
            Paper::Letter => crate::print::PageSize::US_LETTER,
            Paper::A4 => crate::print::PageSize::A4,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Paper::Letter => "US Letter",
            Paper::A4 => "A4",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub print_cell_size_in: f32,
    pub paper: Paper,
    pub print_margin_in: f32,
    pub shaped_gauge_sts_per_4in: f32,
    pub shaped_gauge_rows_per_4in: f32,
    pub shaped_relax_iterations: usize,
    /// Most recent first.
    pub recent_files: Vec<PathBuf>,
    /// US or UK crochet stitch names (display only).
    pub crochet_terms: abyssal_thread_core::CrochetTerms,
    /// Show lengths in cm and gauges per 10 cm (stored in inches).
    pub metric: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            // A common cross-stitch/graphgan print size - big enough to
            // mark off with a pencil while working, small enough that a
            // typical pattern doesn't explode into dozens of pages.
            print_cell_size_in: 0.10,
            paper: Paper::Letter,
            print_margin_in: 0.5,
            // Matches `abyssal_thread_layout::Gauge::default()`.
            shaped_gauge_sts_per_4in: abyssal_thread_layout::REFERENCE_STS_PER_4IN,
            shaped_gauge_rows_per_4in: abyssal_thread_layout::REFERENCE_ROWS_PER_4IN,
            // Matches the CLI build command's `--relax-iterations` default.
            shaped_relax_iterations: 20,
            recent_files: Vec::new(),
            crochet_terms: abyssal_thread_core::CrochetTerms::Us,
            metric: false,
        }
    }
}

impl Settings {
    /// Clamps values a hand-edited or corrupted settings file could put
    /// out of range into the same ranges the UI allows.
    pub fn sanitized(mut self) -> Self {
        let d = Settings::default();
        let fix = |v: f32, lo: f32, hi: f32, dflt: f32| {
            if v.is_finite() {
                v.clamp(lo, hi)
            } else {
                dflt
            }
        };
        self.print_cell_size_in = fix(self.print_cell_size_in, 0.1, 1.0, d.print_cell_size_in);
        self.print_margin_in = fix(self.print_margin_in, 0.1, 2.0, d.print_margin_in);
        self.shaped_gauge_sts_per_4in = fix(
            self.shaped_gauge_sts_per_4in,
            1.0,
            200.0,
            d.shaped_gauge_sts_per_4in,
        );
        self.shaped_gauge_rows_per_4in = fix(
            self.shaped_gauge_rows_per_4in,
            1.0,
            200.0,
            d.shaped_gauge_rows_per_4in,
        );
        self.shaped_relax_iterations = self.shaped_relax_iterations.min(500);
        self.recent_files.truncate(RECENT_LIMIT);
        self
    }
}

/// Moves `path` to the front of `recent`, dropping any earlier entry for
/// the same file and anything past `RECENT_LIMIT`.
pub fn push_recent(recent: &mut Vec<PathBuf>, path: &Path) {
    recent.retain(|p| p != path);
    recent.insert(0, path.to_path_buf());
    recent.truncate(RECENT_LIMIT);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_recent_moves_to_front_without_duplicates() {
        let mut r = vec![PathBuf::from("a.cgp"), PathBuf::from("b.cgp")];
        push_recent(&mut r, Path::new("b.cgp"));
        assert_eq!(r, vec![PathBuf::from("b.cgp"), PathBuf::from("a.cgp")]);
        push_recent(&mut r, Path::new("c.oxs"));
        assert_eq!(r[0], PathBuf::from("c.oxs"));
        assert_eq!(r.len(), 3);
    }

    #[test]
    fn push_recent_caps_the_list() {
        let mut r = Vec::new();
        for i in 0..(RECENT_LIMIT + 5) {
            push_recent(&mut r, Path::new(&format!("{i}.cgp")));
        }
        assert_eq!(r.len(), RECENT_LIMIT);
        assert_eq!(r[0], PathBuf::from(format!("{}.cgp", RECENT_LIMIT + 4)));
    }

    #[test]
    fn sanitized_clamps_out_of_range_values() {
        let s = Settings {
            print_cell_size_in: 50.0,
            print_margin_in: f32::NAN,
            shaped_relax_iterations: 100_000,
            ..Settings::default()
        }
        .sanitized();
        assert_eq!(s.print_cell_size_in, 1.0);
        assert_eq!(s.print_margin_in, Settings::default().print_margin_in);
        assert_eq!(s.shaped_relax_iterations, 500);
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        // An older settings file that only knew about paper size.
        let s: Settings = ron::from_str("(paper: A4)").unwrap();
        assert_eq!(s.paper, Paper::A4);
        assert_eq!(s.print_margin_in, Settings::default().print_margin_in);
        assert!(s.recent_files.is_empty());
    }
}
