//! "New pattern" picker: one card per craft, shown on launch and from
//! File > New Pattern, plus the most recent patterns to reopen. The craft
//! chosen here isn't an app-wide mode - it's just what kind of pattern
//! gets created; after that the pattern itself carries its craft (see
//! `abyssal_thread_core::Craft`).

use super::theme;
use abyssal_thread_core::Craft;
use eframe::egui;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    Blank,
    Picture,
    Text,
    OpenFile,
}

/// What was picked in the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    Start(Craft, Start),
    OpenRecent(PathBuf),
}

/// How many recent patterns the picker lists.
const RECENT_SHOWN: usize = 5;

/// Returns what was picked this frame, if anything. `open` is cleared
/// when the window is closed (or a choice made). `recent` is most recent
/// first; files that no longer exist are skipped.
pub fn show(ctx: &egui::Context, open: &mut bool, recent: &[PathBuf]) -> Option<Choice> {
    let mut choice = None;
    let mut still_open = *open;
    egui::Window::new("New pattern")
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .open(&mut still_open)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("What are you making?");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Close").clicked() {
                        *open = false;
                    }
                });
            });
            ui.weak("Pick a craft, then how you'd like to start.");
            ui.add_space(10.0);
            egui::Grid::new("craft_cards")
                .num_columns(2)
                .spacing([10.0, 10.0])
                .show(ui, |ui| {
                    for (i, craft) in Craft::ALL.into_iter().enumerate() {
                        card(ui, craft, &mut choice);
                        if i % 2 == 1 {
                            ui.end_row();
                        }
                    }
                });

            let existing: Vec<&PathBuf> = recent
                .iter()
                .filter(|p| p.exists())
                .take(RECENT_SHOWN)
                .collect();
            if !existing.is_empty() {
                ui.add_space(12.0);
                ui.label(egui::RichText::new("Recent patterns").strong());
                ui.add_space(2.0);
                for path in existing {
                    ui.horizontal(|ui| {
                        if ui
                            .link(file_name(path))
                            .on_hover_text(path.display().to_string())
                            .clicked()
                        {
                            choice = Some(Choice::OpenRecent(path.clone()));
                        }
                        if let Some(dir) = path.parent() {
                            ui.weak(dir.display().to_string());
                        }
                    });
                }
            }
        });
    if choice.is_some() || !*open {
        still_open = false;
    }
    *open = still_open;
    choice
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn card(ui: &mut egui::Ui, craft: Craft, choice: &mut Option<Choice>) {
    let available = craft.is_available();
    egui::Frame::group(ui.style())
        .fill(theme::ABYSS)
        .rounding(10.0)
        .inner_margin(egui::Margin::same(12.0))
        .show(ui, |ui| {
            ui.set_width(300.0);
            ui.set_min_height(86.0);
            ui.add_enabled_ui(available, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(craft.label())
                            .strong()
                            .size(16.0)
                            .color(theme::BONE),
                    );
                    if !available {
                        ui.weak("- coming soon");
                    }
                });
                ui.small(craft.blurb());
                if available {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        for (label, start) in [
                            ("Blank", Start::Blank),
                            ("From picture", Start::Picture),
                            ("From text", Start::Text),
                            ("Open file...", Start::OpenFile),
                        ] {
                            if ui.small_button(label).clicked() {
                                *choice = Some(Choice::Start(craft, start));
                            }
                        }
                    });
                }
            });
        });
}
