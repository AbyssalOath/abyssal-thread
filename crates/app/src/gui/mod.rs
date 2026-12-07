//! Interactive grid editor + 3D viewport GUI, built on `eframe`/`egui`.
//!
//! Single source of truth is `dsl_source` (the DSL text). The grid editor
//! and 3D viewport are *views* over the compiled `StitchGraph`: editing a
//! grid cell mutates the grid's in-memory representation, re-serializes it
//! back to DSL text, and recompiles from scratch (parse -> eval -> layout
//! -> tension). This keeps the DSL text, the grid, and the 3D view always
//! in sync, at the cost of losing repeat-group/DEF compression on
//! round-trip (see `grid::GridState::to_dsl`) - undo/redo below is the
//! safety net for that, not a fix for it.

pub mod colorwork_grid;
pub mod crossstitch_grid;
pub mod def_builder;
pub mod fonts;
pub mod grid;
pub mod image_import;
pub mod new_pattern;
pub mod recent_colors;
pub mod text_import;
pub mod viewport;

use abyssal_thread_core::{Craft, StitchGraph};
use abyssal_thread_lang::Pattern;
use eframe::egui;
use petgraph::graph::NodeIndex;
use std::path::{Path, PathBuf};

/// How many DSL-text snapshots we keep for undo. Cheap to raise; patterns
/// are small text, so 50 snapshots is nothing memory-wise.
const HISTORY_LIMIT: usize = 50;

/// Where the live pattern is continuously autosaved (see
/// `GoblinApp::recompile_from_dsl`'s success path and the
/// `pending_recovery` field) - a fixed, well-known temp path rather than
/// anything per-session, since recovery only means anything if the next
/// launch knows where to look. A crash (or force-quit, or just forgetting
/// to hit Save) before now meant losing whatever DSL text wasn't written
/// to a real `.cgp` file; this is the safety net for that, independent of
/// undo/redo (which is in-memory only and dies with the process too).
fn autosave_path() -> PathBuf {
    match app_data_dir() {
        Some(dir) => dir.join("autosave.cgp"),
        None => legacy_autosave_path(),
    }
}

/// Where autosaves used to live: the system temp dir. That's
/// wiped on every reboot on many Linux distros (`/tmp` is a tmpfs), which
/// defeats the point of crash recovery, so it's now only a fallback for
/// when no per-user data dir can be found, and read once at startup so
/// an autosave written by an older version isn't lost on upgrade.
fn legacy_autosave_path() -> PathBuf {
    // Include the OS username so two accounts on a shared machine can't
    // collide on the same autosave file.
    let user = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_else(|_| "unknown".to_string());
    std::env::temp_dir().join(format!("abyssal-thread-autosave-{user}.cgp"))
}

/// The per-user application data directory, created if missing:
/// `$XDG_DATA_HOME/abyssal-thread` (default `~/.local/share/...`) on
/// Linux/BSD, `~/Library/Application Support/Abyssal Thread` on macOS,
/// `%LOCALAPPDATA%\Abyssal Thread` on Windows. `None` if the base
/// directory can't be determined or created.
fn app_data_dir() -> Option<PathBuf> {
    let non_empty = |var: &str| {
        std::env::var_os(var)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let dir = if cfg!(target_os = "windows") {
        non_empty("LOCALAPPDATA")
            .or_else(|| non_empty("APPDATA"))?
            .join("Abyssal Thread")
    } else if cfg!(target_os = "macos") {
        non_empty("HOME")?.join("Library/Application Support/Abyssal Thread")
    } else {
        non_empty("XDG_DATA_HOME")
            .or_else(|| non_empty("HOME").map(|h| h.join(".local/share")))?
            .join("abyssal-thread")
    };
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// A safe default file name (no extension) for a pattern named `name`:
/// characters that are awkward or invalid in file names on some OS
/// become `_`, and an empty or missing name becomes "pattern".
fn file_stem_for(name: Option<&str>) -> String {
    let cleaned: String = name
        .unwrap_or("")
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.trim_matches('_').is_empty() {
        "pattern".to_string()
    } else {
        cleaned
    }
}

/// Writes the autosave file. Failures are deliberately ignored: autosave
/// is a background safety net and must never interrupt editing.
fn write_autosave(contents: &str) {
    let _ = std::fs::write(autosave_path(), contents);
}

/// Removes the autosave (and any older temp-dir one) after a
/// deliberate close, where the person has already chosen to save or
/// discard their changes, so they aren't offered "recovery" of work
/// they knowingly closed.
fn clear_autosave() {
    let _ = std::fs::remove_file(autosave_path());
    let _ = std::fs::remove_file(legacy_autosave_path());
}

/// Reads whichever autosave exists, preferring the current location.
fn read_autosave() -> Option<String> {
    std::fs::read_to_string(autosave_path())
        .ok()
        .or_else(|| std::fs::read_to_string(legacy_autosave_path()).ok())
}

/// Whether an expensive follow-up action (here: a full `layout_ring ->
/// relax -> analyze_tension` recompile) should run in response to this
/// frame's change to a `DragValue`/`Slider`. A plain click or keyboard edit
/// applies immediately (`changed()` fires once, `dragged()` is false the
/// whole time). An active click-drag gesture instead fires `changed()` on
/// every pixel of pointer movement - applying on every one of those used
/// to mean one full recompile per pixel dragged, noticeable on anything
/// past amigurumi-scale patterns - so this only reports "commit" once,
/// when the drag actually stops (`drag_stopped()`), regardless of whether
/// this exact frame happened to change the value.
fn commit_after_drag(response: &egui::Response) -> bool {
    response.drag_stopped() || (response.changed() && !response.dragged())
}

/// Which single view fills the central panel. Defaults to `Grid` - the
/// point-and-click cell editor is the primary interface (closer to Stitch
/// Fiddle's workflow); DSL text and the 3D viewport are there when wanted
/// but no longer permanently on screen.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ViewMode {
    Grid,
    Viewport3D,
    Dsl,
    ImageImport,
    TextImport,
    /// Cross stitch only: floss shopping list and fabric/hoop summary.
    Materials,
}

/// Something the person asked for that would replace or close the
/// current pattern, held while the "save changes?" prompt is up (see
/// `GoblinApp::request`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PendingAction {
    /// Show the New Pattern picker.
    New,
    /// Show the Open file dialog.
    Open,
    /// Close the window.
    Close,
}

/// What the person picked in the "save changes?" prompt.
enum UnsavedChoice {
    Save,
    Discard,
    Cancel,
}

const APP_TITLE: &str = "Abyssal Thread";

/// Decodes the bundled app icon into the RGBA form `eframe`'s window/
/// taskbar icon needs. `include_bytes!` (not a runtime file read) because
/// the packaged installers don't ship an `icons/` folder next to the
/// installed executable - this needs to work from wherever the exe ends
/// up, not just from a source checkout.
///
/// Without this, `eframe` falls back to its own default icon - a white
/// "e" (for egui/eframe) on a black background - in the title bar,
/// taskbar, and Alt-Tab switcher.
fn load_app_icon() -> egui::IconData {
    let bytes = include_bytes!("../../icons/128x128.png");
    let image = image::load_from_memory(bytes)
        .expect("bundled app icon should be a valid image")
        .into_rgba8();
    let (width, height) = image.dimensions();
    egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    }
}

pub fn run(initial_input: Option<PathBuf>) -> anyhow::Result<()> {
    let mut app = GoblinApp::default();
    if let Some(path) = initial_input {
        // An explicitly-requested file takes precedence over offering to
        // recover the autosave - the person told us exactly what they
        // want open.
        app.pending_recovery = None;
        app.show_new_pattern = false;
        app.open_file(path);
    }

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_TITLE)
            .with_icon(load_app_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "abyssal-thread",
        native_options,
        Box::new(|_cc| Ok(Box::new(app))),
    )
    .map_err(|e| anyhow::anyhow!("gui error: {e}"))
}

pub struct GoblinApp {
    view_mode: ViewMode,
    dsl_source: String,
    /// Snapshot of `dsl_source` taken when the DSL text box gains focus, so
    /// "Apply" can push the *pre-edit* text onto history rather than
    /// clobbering it with what's already in the box.
    dsl_focus_snapshot: Option<String>,
    pattern_name: Option<String>,
    pattern: Option<Pattern>,
    graph: Option<StitchGraph>,
    grid: grid::GridState,
    /// Transient state for the "add/edit stitch" popup - lives here (not in
    /// `GridState`) because it must survive across frames while `GridState`
    /// itself gets wholesale replaced on every recompile.
    edit_target: Option<grid::PendingEdit>,
    def_builder: def_builder::DefBuilderState,
    viewport: viewport::ViewportState,
    image_import: image_import::ImageImportState,
    text_import: text_import::TextImportState,
    /// `Some` when the currently-loaded pattern is an image-derived
    /// colorwork grid rather than shaped-DSL rounds - drives which editor
    /// the Grid tab shows (see `ViewMode::Grid`'s match arm in `update`)
    /// and is kept in sync with `dsl_source`/`graph` by
    /// `sync_dsl_from_colorwork` and `recompile_from_dsl`.
    colorwork: Option<colorwork_grid::ColorworkGridState>,
    /// Which craft the loaded pattern is for - derived from the pattern
    /// text on every recompile (see `recompile_from_dsl`), never set as
    /// an independent mode.
    craft: Craft,
    /// `Some` when a cross-stitch chart is loaded. For cross stitch,
    /// `dsl_source` holds the chart's `.cgp` text (see
    /// `abyssal_thread_crossstitch::cgp`), so undo/redo/autosave work
    /// exactly as they do for crochet.
    xstitch: Option<crossstitch_grid::CrossStitchState>,
    /// The "New pattern" craft picker window.
    show_new_pattern: bool,
    selected_nodes: Vec<NodeIndex>,
    history: Vec<String>,
    future: Vec<String>,
    status: String,
    /// The file the current pattern was last opened from or saved to;
    /// `None` for a new, never-saved pattern. Plain "Save" writes here,
    /// or asks for a location when it's `None`.
    current_file: Option<PathBuf>,
    /// `dsl_source` as of the last open/save/new. The pattern has unsaved
    /// changes exactly when the two differ, so undoing back to the saved
    /// state counts as clean again.
    saved_source: String,
    /// An action waiting on the "save changes?" prompt.
    pending_action: Option<PendingAction>,
    /// Set once unsaved changes have been dealt with for a window close,
    /// so the close that follows isn't intercepted again.
    close_confirmed: bool,
    /// Last title sent to the OS window, so it's only resent on change.
    window_title: String,
    export_svg_path: String,
    export_obj_path: String,
    export_legend_path: String,
    export_pdf_path: String,
    print_cell_size_in: f32,
    print_page_size: crate::print::PageSize,
    print_margin_in: f32,
    /// Swatch gauge for shaped patterns: stitches/rows per 4 inches, fed
    /// into `abyssal_thread_layout::Gauge` and threaded through
    /// `layout_ring`/`analyze_tension` in `recompile_from_dsl`. Mirrors the
    /// `gauge_sts_per_4in`/`gauge_rows_per_4in` fields already on
    /// `ImageImportState`/`ColorworkGridState`/`TextImportState`, but drives
    /// 3D layout + tension analysis rather than a pixel grid's stitch
    /// count. Only shown/relevant when `self.colorwork` is `None` (i.e. a
    /// shaped, not colorwork, pattern is loaded) - see the `ViewMode::Grid`
    /// arm in `update`.
    shaped_gauge_sts_per_4in: f32,
    shaped_gauge_rows_per_4in: f32,
    /// Mass-spring relaxation passes run after `layout_ring` (see
    /// `abyssal_thread_layout::relax`) - refines the closed-form ring
    /// layout for asymmetric patterns instead of leaving it as pure
    /// per-round circular placement. 0 disables it.
    shaped_relax_iterations: usize,
    /// `StitchGraph::warnings` from the most recent successful compile
    /// (currently: a raw `DEF` body's `%-N`/`%+N` reference that fell out
    /// of range). Cleared at the start of every `recompile_from_dsl` call
    /// and repopulated only on success, so a stale warning from a
    /// since-fixed pattern doesn't linger. Surfaced via a hoverable
    /// indicator in the bottom status bar.
    compile_warnings: Vec<String>,
    /// Shared recently-used-colors strip between the colorwork palette and
    /// the shaped grid editor's per-stitch color picker - see
    /// `recent_colors` module doc.
    recent_colors: recent_colors::RecentColors,
    /// `Some(recovered_dsl_text)` when a non-empty autosave file was found
    /// at startup, offered to the person via a recovery prompt in `update`
    /// before anything else renders. `None` once they've made a choice
    /// (recover or discard) for this session, or if the CLI was given a
    /// specific file to open instead (see `run`).
    pending_recovery: Option<String>,
    /// In-flight "is a newer version available" check, polled non-
    /// blockingly (`try_recv`) once per frame in `update` - see
    /// `crate::update` for why this is a background thread + channel
    /// rather than a direct blocking call. `update_check_is_manual`
    /// distinguishes the silent startup check (errors are swallowed - no
    /// internet shouldn't nag the user) from an explicit "Check for
    /// Updates" click (errors get a status message).
    update_check_rx:
        Option<std::sync::mpsc::Receiver<anyhow::Result<Option<crate::update::ReleaseInfo>>>>,
    update_check_is_manual: bool,
    update_available: Option<crate::update::ReleaseInfo>,
    show_update_dialog: bool,
    /// In-flight installer download, started from the update dialog's
    /// "Download & Install" button - see `crate::update::download_async`.
    update_download_rx: Option<std::sync::mpsc::Receiver<anyhow::Result<std::path::PathBuf>>>,
    update_downloading: bool,
}

impl Default for GoblinApp {
    fn default() -> Self {
        // Start directly in a blank colorwork canvas rather than a
        // one-round shaped-stitch placeholder ("6sc") - the Grid tab is
        // meant to be a paintable grid from the moment the app opens, not
        // something that only becomes a real grid after importing an
        // image. `recompile_from_dsl` (called below) already knows how to
        // detect a `COLORGRID:` pattern and populate `self.colorwork`
        // accordingly, so no other startup logic needs to change.
        let blank_grid = abyssal_thread_core::ColorGrid::new(20, 20, [255, 255, 255]);
        let blank_dsl = abyssal_thread_lang::color_grid_to_dsl(Some("untitled"), &blank_grid);

        let mut app = Self {
            view_mode: ViewMode::Grid,
            dsl_source: blank_dsl,
            dsl_focus_snapshot: None,
            pattern_name: Some("untitled".to_string()),
            pattern: None,
            graph: None,
            grid: grid::GridState::default(),
            edit_target: None,
            def_builder: def_builder::DefBuilderState::default(),
            viewport: viewport::ViewportState::default(),
            image_import: image_import::ImageImportState::default(),
            text_import: text_import::TextImportState::default(),
            colorwork: None,
            craft: Craft::Crochet,
            xstitch: None,
            show_new_pattern: true,
            selected_nodes: Vec::new(),
            history: Vec::new(),
            future: Vec::new(),
            status: String::new(),
            current_file: None,
            saved_source: String::new(),
            pending_action: None,
            close_confirmed: false,
            window_title: String::new(),
            export_svg_path: "chart.svg".to_string(),
            export_obj_path: "armature.obj".to_string(),
            export_legend_path: "legend.txt".to_string(),
            export_pdf_path: "pattern.pdf".to_string(),
            // A common cross-stitch/graphgan print size - big enough to
            // mark off with a pencil while working, small enough that a
            // typical pattern doesn't explode into dozens of pages.
            print_cell_size_in: 0.10,
            print_page_size: crate::print::PageSize::US_LETTER,
            print_margin_in: 0.5,
            // Matches `abyssal_thread_layout::Gauge::default()` (a no-op
            // relative to the old hardcoded-only behavior) and the same
            // "typical worsted weight" starting point used by the
            // colorwork gauge fields elsewhere in the GUI.
            shaped_gauge_sts_per_4in: abyssal_thread_layout::REFERENCE_STS_PER_4IN,
            shaped_gauge_rows_per_4in: abyssal_thread_layout::REFERENCE_ROWS_PER_4IN,
            // Matches the CLI build command's `--relax-iterations` default.
            shaped_relax_iterations: 20,
            compile_warnings: Vec::new(),
            recent_colors: recent_colors::RecentColors::default(),
            pending_recovery: None,
            update_check_rx: None,
            update_check_is_manual: false,
            update_available: None,
            show_update_dialog: false,
            update_download_rx: None,
            update_downloading: false,
        };
        app.recompile_from_dsl();
        app.saved_source = app.dsl_source.clone();
        // Silent startup check - see `poll_update_check`'s doc comment for
        // why failures here (most commonly: no internet) never surface to
        // the user.
        app.update_check_rx = Some(crate::update::check_async(
            env!("CARGO_PKG_VERSION").to_string(),
        ));
        // Checked after the fresh blank-canvas state is already fully
        // built and compiled, so declining recovery (or the file being
        // unreadable/empty) just leaves that normal blank start in place -
        // this is purely additive, not a precondition for startup to work.
        if let Some(recovered) = read_autosave() {
            if !recovered.trim().is_empty() && recovered != app.dsl_source {
                app.pending_recovery = Some(recovered);
                // Recovering picks the pattern; the picker comes back
                // only if they discard it (see the recovery prompt).
                app.show_new_pattern = false;
            }
        }
        app
    }
}

impl GoblinApp {
    fn recompile_from_dsl(&mut self) {
        self.compile_warnings.clear();
        if abyssal_thread_crossstitch::is_chart_source(&self.dsl_source) {
            self.recompile_chart();
            return;
        }
        match abyssal_thread_lang::parser::parse(&self.dsl_source) {
            Ok(pattern) => {
                self.pattern_name = pattern.name.clone();
                match abyssal_thread_lang::eval::eval(&pattern) {
                    Ok(mut g) => {
                        if let Some(color_grid) = &pattern.color_grid {
                            // Colorwork mode: flat-row layout, no tension
                            // analysis (it isn't meaningful for a
                            // straight-down-attached image grid).
                            abyssal_thread_layout::layout_flat_grid(
                                &mut g,
                                abyssal_thread_layout::FLAT_GRID_CELL_MM,
                            );
                            // Update the existing paint-grid state in place
                            // rather than replacing it wholesale. This used
                            // to call `ColorworkGridState::from_grid(...)`
                            // unconditionally, which resets `selected` to 0
                            // (and drops any not-yet-painted "+Add color"
                            // swatches) - since every single paint calls
                            // `sync_dsl_from_colorwork` -> here, that meant
                            // the color selection silently reverted to
                            // black after literally every click.
                            match &mut self.colorwork {
                                Some(existing) => {
                                    existing.grid = color_grid.clone();
                                    existing.sync_pending_from_grid();
                                    existing.mark_texture_dirty();
                                }
                                None => {
                                    self.colorwork =
                                        Some(colorwork_grid::ColorworkGridState::from_grid(
                                            color_grid.clone(),
                                        ));
                                }
                            }
                        } else {
                            let gauge = abyssal_thread_layout::Gauge {
                                sts_per_4in: self.shaped_gauge_sts_per_4in,
                                rows_per_4in: self.shaped_gauge_rows_per_4in,
                            };
                            abyssal_thread_layout::layout_ring(&mut g, gauge);
                            abyssal_thread_layout::relax(
                                &mut g,
                                gauge,
                                self.shaped_relax_iterations,
                            );
                            abyssal_thread_layout::analyze_tension(&mut g, gauge);
                            self.grid = grid::GridState::from_graph(&g);
                            self.colorwork = None;
                        }
                        // e.g. a raw `DEF` body's `%-N`/`%+N` reference that
                        // fell out of range - see `StitchGraph::warnings`'s
                        // doc comment. Cloned ahead of the move into
                        // `self.graph` below.
                        self.compile_warnings = g.warnings.clone();
                        self.craft = Craft::Crochet;
                        self.xstitch = None;
                        if self.view_mode == ViewMode::Materials {
                            self.view_mode = ViewMode::Grid;
                        }
                        self.graph = Some(g);
                        self.pattern = Some(pattern);
                        self.status = "Compiled OK.".to_string();
                        // Best-effort: a successfully-compiling pattern is
                        // exactly the state worth recovering after a crash
                        // or force-quit. Errors are deliberately swallowed
                        // - this is a safety net running silently in the
                        // background, not a user-facing save action, and a
                        // transient disk issue here shouldn't surface as a
                        // confusing status message overwriting "Compiled OK."
                        write_autosave(&self.dsl_source);
                    }
                    Err(e) => self.status = format!("eval error: {e}"),
                }
            }
            Err(e) => self.status = format!("parse error: {e}"),
        }
    }

    /// Cross-stitch half of `recompile_from_dsl`: parses `dsl_source` as a
    /// cross-stitch `.cgp` and updates the chart editor in place (keeping
    /// its selected floss/zoom/source image, the same reason the
    /// colorwork branch above updates rather than replaces).
    fn recompile_chart(&mut self) {
        match abyssal_thread_crossstitch::parse_cgp(&self.dsl_source) {
            Ok(chart) => {
                self.pattern_name = chart.name.clone();
                let chart_craft = chart.craft.craft();
                match &mut self.xstitch {
                    Some(state) => state.replace_chart(chart),
                    None => self.xstitch = Some(crossstitch_grid::CrossStitchState::new(chart)),
                }
                self.craft = chart_craft;
                self.graph = None;
                self.pattern = None;
                self.colorwork = None;
                self.selected_nodes.clear();
                if self.view_mode == ViewMode::Viewport3D {
                    self.view_mode = ViewMode::Grid;
                }
                self.status = "Chart OK.".to_string();
                write_autosave(&self.dsl_source);
            }
            Err(e) => self.status = format!("chart error: {e}"),
        }
    }

    /// Mirrors `sync_dsl_from_colorwork` for the cross-stitch editor.
    fn sync_dsl_from_xstitch(&mut self) {
        let Some(state) = &self.xstitch else { return };
        let old = self.dsl_source.clone();
        let new = abyssal_thread_crossstitch::to_cgp(&state.chart);
        if new != old {
            self.push_history(old);
        }
        self.dsl_source = new;
        self.recompile_from_dsl();
    }

    /// Replaces the current pattern with a cross-stitch chart.
    fn load_chart(&mut self, mut chart: abyssal_thread_crossstitch::Chart) {
        if chart.name.is_none() {
            chart.name = Some("untitled".to_string());
        }
        self.push_history(self.dsl_source.clone());
        self.dsl_source = abyssal_thread_crossstitch::to_cgp(&chart);
        self.recompile_from_dsl();
    }

    fn new_blank_crochet(&mut self) {
        let blank = abyssal_thread_core::ColorGrid::new(20, 20, [255, 255, 255]);
        self.push_history(self.dsl_source.clone());
        self.dsl_source = abyssal_thread_lang::color_grid_to_dsl(Some("untitled"), &blank);
        self.colorwork = None;
        self.recompile_from_dsl();
    }

    /// A blank chart for any grid craft, at the craft's default size,
    /// with its closest-to-black color ready to draw with.
    fn new_blank_chart(&mut self, craft: abyssal_thread_crossstitch::GridCraft) {
        use abyssal_thread_crossstitch::Floss;
        let mut chart = abyssal_thread_crossstitch::Chart::new_for(craft);
        chart.name = Some("untitled".to_string());
        let black = match craft.default_catalog() {
            Some(cat) => Floss::from_thread(cat.nearest([0, 0, 0]), 'X'),
            None => Floss::free([0, 0, 0], 'X'),
        };
        chart.add_floss(black);
        self.xstitch = None;
        self.load_chart(chart);
    }

    /// Whether the loaded chart can be saved as OXS - the format only
    /// defines cross stitch (and diamond painting, which uses its full
    /// stitches).
    fn chart_supports_oxs(&self) -> bool {
        use abyssal_thread_crossstitch::GridCraft;
        self.xstitch.as_ref().is_some_and(|s| {
            matches!(
                s.chart.craft,
                GridCraft::CrossStitch | GridCraft::DiamondPainting
            )
        })
    }

    fn start_new_pattern(&mut self, craft: Craft, start: new_pattern::Start) {
        use new_pattern::Start;
        if start == Start::OpenFile {
            let mut dialog = rfd::FileDialog::new();
            dialog = match craft {
                Craft::CrossStitch | Craft::DiamondPainting => dialog
                    .add_filter("Chart pattern", &["oxs", "cgp"])
                    .add_filter("OXS (MacStitch/WinStitch/KXStitch)", &["oxs"]),
                _ => dialog.add_filter("Pattern", &["cgp"]),
            };
            if let Some(path) = dialog.pick_file() {
                self.open_file(path);
            } else {
                self.show_new_pattern = true;
            }
            return;
        }
        match abyssal_thread_crossstitch::GridCraft::from_craft(craft) {
            Some(grid) => self.new_blank_chart(grid),
            None => self.new_blank_crochet(),
        }
        self.mark_new_document(None);
        self.view_mode = match start {
            Start::Picture => ViewMode::ImageImport,
            Start::Text => ViewMode::TextImport,
            _ => ViewMode::Grid,
        };
    }

    /// Serializes `self.grid` back to DSL text and recompiles. If the
    /// pre-edit grid had any cell derived from a `DEF` custom stitch
    /// (anywhere in the pattern, not just the round actually touched -
    /// `to_dsl` re-serializes every round from scratch each time), this
    /// edit flattens it/them to raw stitches - see `GridCell::def_origin`'s
    /// doc comment for why that's not automatically reconstructed. Rather
    /// than let that happen invisibly, this appends a specific note to the
    /// status bar naming exactly which custom stitch(es) just got
    /// flattened, right when it happens.
    fn sync_dsl_from_grid(&mut self) {
        let flattened = self.grid.def_derived_names();
        let old = self.dsl_source.clone();
        let new = self.grid.to_dsl(self.pattern_name.as_deref());
        if new != old {
            self.push_history(old);
        }
        self.dsl_source = new;
        self.recompile_from_dsl();
        if !flattened.is_empty() {
            self.status = format!(
                "{} NOTE: flattened custom stitch(es) [{}] to raw stitches in the saved DSL \
                 text - their DEF: definitions are untouched, but no round now invokes them by \
                 name. Undo to recover, or edit the DSL tab directly to keep using them.",
                self.status,
                flattened.join(", "),
            );
        }
    }

    /// Mirrors `sync_dsl_from_grid` for the colorwork paint grid: whenever a
    /// cell is painted, re-serialize `self.colorwork`'s `ColorGrid` back to
    /// DSL text and recompile, keeping DSL text and the 3D view in sync
    /// with manual touch-ups the same way the shaped-stitch grid does.
    fn sync_dsl_from_colorwork(&mut self) {
        let Some(state) = &self.colorwork else { return };
        let old = self.dsl_source.clone();
        let new = abyssal_thread_lang::color_grid_to_dsl(self.pattern_name.as_deref(), &state.grid);
        if new != old {
            self.push_history(old);
        }
        self.dsl_source = new;
        self.recompile_from_dsl();
    }

    /// Loads an Image Import result (grid + source photo) as the active
    /// pattern. Builds `self.colorwork` directly via `from_image_import`
    /// *before* calling `recompile_from_dsl` - that function's own
    /// colorwork branch only ever updates an existing `ColorworkGridState`
    /// in place (see its doc comment), so constructing it here first is
    /// what actually attaches the source image; if we instead let
    /// `recompile_from_dsl` create the state (as it would if `self.colorwork`
    /// was still `None`), it would only know about the parsed `ColorGrid`
    /// from DSL text, which has no way to carry an original photo at all.
    fn load_color_grid(&mut self, payload: image_import::GridImportPayload) {
        if let Some((mut chart, convert)) = payload.chart {
            chart.name = self.pattern_name.clone();
            self.xstitch = Some(crossstitch_grid::CrossStitchState::from_import(
                chart.clone(),
                payload.source,
                payload.colors,
                payload.filter,
                convert,
            ));
            self.load_chart(chart);
            self.view_mode = ViewMode::Grid;
            return;
        }
        self.push_history(self.dsl_source.clone());
        self.dsl_source =
            abyssal_thread_lang::color_grid_to_dsl(self.pattern_name.as_deref(), &payload.grid);
        self.colorwork = Some(colorwork_grid::ColorworkGridState::from_image_import(
            payload.grid,
            payload.source,
            payload.colors,
            payload.filter,
            payload.filet,
            payload.fill_threshold,
            payload.invert_threshold,
        ));
        self.recompile_from_dsl();
        self.view_mode = ViewMode::Grid;
    }

    fn push_history(&mut self, prev: String) {
        self.history.push(prev);
        if self.history.len() > HISTORY_LIMIT {
            self.history.remove(0);
        }
        self.future.clear();
    }

    fn undo(&mut self) {
        if let Some(prev) = self.history.pop() {
            self.future.push(self.dsl_source.clone());
            self.dsl_source = prev;
            self.recompile_from_dsl();
        }
    }

    fn redo(&mut self) {
        if let Some(next) = self.future.pop() {
            self.history.push(self.dsl_source.clone());
            self.dsl_source = next;
            self.recompile_from_dsl();
        }
    }

    /// Whether the pattern has changed since it was last opened, saved
    /// or created.
    fn is_dirty(&self) -> bool {
        self.dsl_source != self.saved_source
    }

    /// The current file's name, or "Untitled" for a never-saved pattern.
    fn display_name(&self) -> String {
        self.current_file
            .as_deref()
            .and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Untitled".to_string())
    }

    /// Makes what's now in `dsl_source` a fresh document tied to `file`:
    /// clean, and with no undo history reaching back into whatever
    /// pattern was open before. Without clearing history, undoing after
    /// an Open and then saving would overwrite the opened file with the
    /// previous pattern.
    fn mark_new_document(&mut self, file: Option<PathBuf>) {
        self.current_file = file;
        self.saved_source = self.dsl_source.clone();
        self.history.clear();
        self.future.clear();
    }

    /// Runs `action` now if there's nothing unsaved, otherwise asks about
    /// saving first (see `show_unsaved_prompt`).
    fn request(&mut self, action: PendingAction, ctx: &egui::Context) {
        if self.is_dirty() {
            self.pending_action = Some(action);
        } else {
            self.perform(action, ctx);
        }
    }

    fn perform(&mut self, action: PendingAction, ctx: &egui::Context) {
        match action {
            PendingAction::New => self.show_new_pattern = true,
            PendingAction::Open => self.open_dialog(),
            PendingAction::Close => {
                self.close_confirmed = true;
                clear_autosave();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn open_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new()
            .add_filter("Pattern", &["cgp", "oxs"])
            .add_filter("Abyssal Thread pattern (any craft)", &["cgp"])
            .add_filter("OXS cross stitch (MacStitch/WinStitch/KXStitch)", &["oxs"]);
        if let Some(dir) = self.current_file.as_deref().and_then(Path::parent) {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.pick_file() {
            self.open_file(path);
        }
    }

    /// Opens a `.cgp` or `.oxs` file as the current document. On a read
    /// or OXS error the current pattern is left untouched.
    fn open_file(&mut self, path: PathBuf) {
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                self.status = format!("couldn't read {}: {e}", path.display());
                return;
            }
        };
        let is_oxs = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("oxs"));
        if is_oxs {
            if !self.load_oxs(&path, &text) {
                return;
            }
        } else {
            self.dsl_source = text;
            self.recompile_from_dsl();
        }
        self.mark_new_document(Some(path));
    }

    /// Loads OXS text into the chart editor. Returns whether it parsed.
    fn load_oxs(&mut self, path: &Path, text: &str) -> bool {
        match abyssal_thread_crossstitch::parse_oxs(text) {
            Ok(abyssal_thread_crossstitch::OxsImport {
                mut chart,
                warnings,
            }) => {
                if chart.name.is_none() {
                    chart.name = path.file_stem().map(|s| s.to_string_lossy().into_owned());
                }
                self.xstitch = None;
                self.load_chart(chart);
                self.view_mode = ViewMode::Grid;
                if !warnings.is_empty() {
                    self.status = format!("{} NOTE: {}", self.status, warnings.join("; "));
                }
                true
            }
            Err(e) => {
                self.status = format!("couldn't open {}: {e}", path.display());
                false
            }
        }
    }

    /// Saves to the current file, asking where first if there isn't one.
    /// Returns whether the pattern was actually saved.
    fn save(&mut self) -> bool {
        match self.current_file.clone() {
            Some(path) => self.write_to(path),
            None => self.save_as(),
        }
    }

    /// Asks where to save, then saves there. Returns whether it saved
    /// (false if the dialog was cancelled or the write failed).
    fn save_as(&mut self) -> bool {
        let mut dialog = rfd::FileDialog::new();
        dialog = if self.chart_supports_oxs() {
            dialog
                .add_filter(format!("{} pattern (.cgp)", self.craft.label()), &["cgp"])
                .add_filter("OXS (MacStitch/WinStitch/KXStitch)", &["oxs"])
        } else {
            dialog.add_filter(format!("{} pattern", self.craft.label()), &["cgp"])
        };
        dialog = match &self.current_file {
            Some(path) => {
                if let Some(dir) = path.parent() {
                    dialog = dialog.set_directory(dir);
                }
                dialog.set_file_name(self.display_name())
            }
            None => dialog.set_file_name(format!(
                "{}.cgp",
                file_stem_for(self.pattern_name.as_deref())
            )),
        };
        match dialog.save_file() {
            Some(path) => self.write_to(path),
            None => false,
        }
    }

    /// Writes the pattern to `path` (as OXS if the extension says so) and,
    /// on success, makes `path` the current file.
    fn write_to(&mut self, path: PathBuf) -> bool {
        let is_oxs = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("oxs"));
        let contents = if is_oxs {
            match &self.xstitch {
                Some(state) if self.chart_supports_oxs() => {
                    abyssal_thread_crossstitch::to_oxs(&state.chart)
                }
                Some(state) => {
                    self.status = format!(
                        "OXS is a cross-stitch format - save {} charts as .cgp",
                        state.chart.craft.label().to_lowercase()
                    );
                    return false;
                }
                None => {
                    self.status =
                        "OXS is a cross-stitch format - save crochet patterns as .cgp".to_string();
                    return false;
                }
            }
        } else {
            self.dsl_source.clone()
        };
        match std::fs::write(&path, contents) {
            Ok(()) => {
                self.status = format!("saved to {}", path.display());
                self.current_file = Some(path);
                self.saved_source = self.dsl_source.clone();
                true
            }
            Err(e) => {
                self.status = format!("couldn't write {}: {e}", path.display());
                false
            }
        }
    }

    /// The modal "save changes?" prompt for `pending_action`. A dimmed
    /// layer over the whole window swallows clicks meant for the app
    /// underneath while it's up.
    fn show_unsaved_prompt(&mut self, ctx: &egui::Context) {
        let Some(action) = self.pending_action else {
            return;
        };
        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("unsaved_prompt_blocker"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                ui.allocate_rect(screen, egui::Sense::click_and_drag());
                ui.painter()
                    .rect_filled(screen, 0.0, egui::Color32::from_black_alpha(110));
            });

        let doing = match action {
            PendingAction::New => "starting a new pattern",
            PendingAction::Open => "opening another file",
            PendingAction::Close => "closing",
        };
        let question = format!(
            "Save changes to \"{}\" before {doing}?",
            self.display_name()
        );
        let mut choice = None;
        egui::Window::new("Unsaved changes")
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Tooltip)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label(question);
                ui.weak("If you don't save, your changes will be lost.");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        choice = Some(UnsavedChoice::Save);
                    }
                    if ui.button("Don't Save").clicked() {
                        choice = Some(UnsavedChoice::Discard);
                    }
                    if ui.button("Cancel").clicked() {
                        choice = Some(UnsavedChoice::Cancel);
                    }
                });
            });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            choice = Some(UnsavedChoice::Cancel);
        }
        match choice {
            None => {}
            Some(UnsavedChoice::Cancel) => self.pending_action = None,
            Some(UnsavedChoice::Discard) => {
                self.pending_action = None;
                self.perform(action, ctx);
            }
            Some(UnsavedChoice::Save) => {
                // A cancelled Save As (or failed write) keeps the
                // prompt up rather than carrying on and losing work.
                if self.save() {
                    self.pending_action = None;
                    self.perform(action, ctx);
                }
            }
        }
    }

    /// Keeps the OS window title showing the file name, with a leading
    /// `*` while there are unsaved changes.
    fn update_window_title(&mut self, ctx: &egui::Context) {
        let title = format!(
            "{}{} - {APP_TITLE}",
            if self.is_dirty() { "*" } else { "" },
            self.display_name()
        );
        if title != self.window_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }
    }

    fn export_svg(&mut self) {
        // Colorwork patterns need the colored chart (export_color_chart_svg),
        // not export_svg_chart's stitch-symbol chart - the latter draws
        // every stitch as the same "sc" symbol since colorwork graphs are
        // all-SingleCrochet, silently discarding all color information.
        // This was a real bug: exporting SVG from this toolbar while
        // editing a colorwork pattern produced a useless uniform grid
        // instead of the actual image.
        if let Some(state) = &self.xstitch {
            let svg = abyssal_thread_crossstitch::export::export_chart_svg(&state.chart);
            match std::fs::write(&self.export_svg_path, svg) {
                Ok(()) => self.status = format!("wrote SVG chart to {}", self.export_svg_path),
                Err(e) => self.status = format!("couldn't write {}: {e}", self.export_svg_path),
            }
            return;
        }
        if let Some(state) = &self.colorwork {
            let chart = abyssal_thread_export::export_color_chart_svg(&state.grid);
            match std::fs::write(&self.export_svg_path, chart) {
                Ok(()) => self.status = format!("wrote SVG chart to {}", self.export_svg_path),
                Err(e) => self.status = format!("couldn't write {}: {e}", self.export_svg_path),
            }
            return;
        }
        let Some(g) = &self.graph else {
            self.status = "nothing compiled to export yet".to_string();
            return;
        };
        let chart = abyssal_thread_export::export_svg_chart(g);
        match std::fs::write(&self.export_svg_path, chart) {
            Ok(()) => self.status = format!("wrote SVG chart to {}", self.export_svg_path),
            Err(e) => self.status = format!("couldn't write {}: {e}", self.export_svg_path),
        }
    }

    /// Colorwork-only: writes the hex/name legend for the currently loaded
    /// colorwork pattern - or, for a filet mesh chart, the foundation chain
    /// and written block/space row instructions instead, since a filet
    /// chart has no yarn-color legend to speak of. Exposed in the top
    /// toolbar (not just the Image Import tab) so it's still reachable
    /// after sending a grid to the paint editor and making manual
    /// touch-ups there.
    fn export_legend(&mut self) {
        if let Some(state) = &self.xstitch {
            let text = abyssal_thread_crossstitch::export::materials_text(&state.chart);
            match std::fs::write(&self.export_legend_path, text) {
                Ok(()) => self.status = format!("wrote floss list to {}", self.export_legend_path),
                Err(e) => self.status = format!("couldn't write {}: {e}", self.export_legend_path),
            }
            return;
        }
        let Some(state) = &self.colorwork else {
            self.status = "legend export is only available for colorwork patterns".to_string();
            return;
        };
        let text = match state.filet {
            Some(colors) => {
                abyssal_thread_export::write_filet_instructions(&state.grid, colors.block)
            }
            None => abyssal_thread_export::export_color_grid_legend(&state.grid),
        };
        match std::fs::write(&self.export_legend_path, text) {
            Ok(()) => self.status = format!("wrote legend to {}", self.export_legend_path),
            Err(e) => self.status = format!("couldn't write {}: {e}", self.export_legend_path),
        }
    }

    /// The written-instructions text to embed in a filet chart's PDF, or
    /// `None` for a non-filet colorwork pattern (which gets the existing
    /// color-legend-only PDF).
    fn filet_pdf_instructions(&self) -> Option<String> {
        let state = self.colorwork.as_ref()?;
        let colors = state.filet?;
        Some(abyssal_thread_export::write_filet_instructions(
            &state.grid,
            colors.block,
        ))
    }

    /// Colorwork-only, same reasoning as `export_legend`: writes the
    /// multi-page tiled pattern PDF to a user-chosen path (see `print.rs`).
    fn export_pdf(&mut self) {
        let cell_mm = self.print_cell_size_in * 25.4;
        let name = self
            .pattern_name
            .clone()
            .unwrap_or_else(|| "pattern".to_string());
        let instructions = self.filet_pdf_instructions();
        let result = if let Some(state) = &self.xstitch {
            crate::print_crossstitch::generate_cross_stitch_pdf(
                &state.chart,
                cell_mm,
                &name,
                Path::new(&self.export_pdf_path),
                self.print_page_size,
                self.print_margin_in * 25.4,
            )
        } else if let Some(state) = &self.colorwork {
            crate::print::generate_pattern_pdf(
                &state.grid,
                cell_mm,
                &name,
                Path::new(&self.export_pdf_path),
                self.print_page_size,
                self.print_margin_in * 25.4,
                instructions.as_deref(),
            )
        } else if let Some(g) = &self.graph {
            crate::print_shaped::generate_shaped_pattern_pdf(
                g,
                cell_mm,
                &name,
                Path::new(&self.export_pdf_path),
                self.print_page_size,
                self.print_margin_in * 25.4,
            )
        } else {
            self.status = "nothing compiled to export yet".to_string();
            return;
        };
        match result {
            Ok(()) => self.status = format!("wrote pattern PDF to {}", self.export_pdf_path),
            Err(e) => self.status = format!("couldn't write {}: {e}", self.export_pdf_path),
        }
    }

    /// Writes the pattern PDF to a temp file and opens it in the OS's
    /// default PDF viewer - from there the user hits that viewer's own
    /// Print button. See the module doc on `print.rs` for why this (rather
    /// than a direct "send to printer" call) is the actual reliable
    /// cross-platform approach.
    fn print_chart(&mut self) {
        let cell_mm = self.print_cell_size_in * 25.4;
        let name = self
            .pattern_name
            .clone()
            .unwrap_or_else(|| "pattern".to_string());
        let instructions = self.filet_pdf_instructions();
        let result = if let Some(state) = &self.xstitch {
            crate::print_crossstitch::print_cross_stitch_via_system_default(
                &state.chart,
                cell_mm,
                &name,
                self.print_page_size,
                self.print_margin_in * 25.4,
            )
        } else if let Some(state) = &self.colorwork {
            crate::print::print_via_system_default(
                &state.grid,
                cell_mm,
                &name,
                self.print_page_size,
                self.print_margin_in * 25.4,
                instructions.as_deref(),
            )
        } else if let Some(g) = &self.graph {
            crate::print_shaped::print_shaped_via_system_default(
                g,
                cell_mm,
                &name,
                self.print_page_size,
                self.print_margin_in * 25.4,
            )
        } else {
            self.status = "nothing compiled to print yet".to_string();
            return;
        };
        match result {
            Ok(()) => self.status = "opened pattern PDF for printing - select Color (not Grayscale/B&W) in the print dialog".to_string(),
            Err(e) => self.status = format!("couldn't open print dialog: {e}"),
        }
    }

    fn export_obj(&mut self) {
        let Some(g) = &self.graph else {
            self.status = "nothing compiled to export yet".to_string();
            return;
        };
        let obj_text = abyssal_thread_export::export_obj(g);
        match std::fs::write(&self.export_obj_path, obj_text) {
            Ok(()) => self.status = format!("wrote OBJ armature to {}", self.export_obj_path),
            Err(e) => self.status = format!("couldn't write {}: {e}", self.export_obj_path),
        }
    }

    /// Starts a background update check (see `crate::update::check_async`),
    /// replacing any still-running one - the "Check for Updates" button is
    /// disabled while `update_check_rx` is `Some` (see its `show` call
    /// site), so in practice this only ever restarts the silent startup
    /// check, which is harmless.
    fn start_update_check(&mut self, manual: bool) {
        self.update_check_is_manual = manual;
        self.update_check_rx = Some(crate::update::check_async(
            env!("CARGO_PKG_VERSION").to_string(),
        ));
    }

    /// Polls the in-flight update check, if any, without blocking. Called
    /// once per frame from `update`. A failed *automatic* check (most
    /// commonly: no internet) is swallowed entirely - the whole point of
    /// running it silently at startup is that it must never nag someone
    /// who's offline. A failed *manual* check (the toolbar button) gets a
    /// status message, since the person explicitly asked and deserves to
    /// know why nothing happened.
    fn poll_update_check(&mut self) {
        let Some(rx) = &self.update_check_rx else {
            return;
        };
        let Ok(result) = rx.try_recv() else { return };
        self.update_check_rx = None;
        match result {
            Ok(Some(info)) => {
                self.status = format!(
                    "Version {} is available (you have {}).",
                    info.version,
                    env!("CARGO_PKG_VERSION")
                );
                self.update_available = Some(info);
                self.show_update_dialog = true;
            }
            Ok(None) => {
                if self.update_check_is_manual {
                    self.status = "You're up to date.".to_string();
                }
            }
            Err(e) => {
                if self.update_check_is_manual {
                    self.status = format!("couldn't check for updates: {e}");
                }
            }
        }
    }

    /// Polls the in-flight installer download, if any. On success, hands
    /// the downloaded file to the OS's default handler for it (runs the
    /// installer on Windows, mounts the disk image on macOS, opens
    /// whatever's registered for `.AppImage`/`.deb` on Linux) - the exact
    /// same thing double-clicking a manually downloaded file would do.
    fn poll_update_download(&mut self) {
        let Some(rx) = &self.update_download_rx else {
            return;
        };
        let Ok(result) = rx.try_recv() else { return };
        self.update_download_rx = None;
        self.update_downloading = false;
        match result {
            Ok(path) => match opener::open(&path) {
                Ok(()) => {
                    self.status = format!(
                        "downloaded update to {} - continue in the installer that just opened",
                        path.display()
                    );
                    self.show_update_dialog = false;
                }
                Err(e) => {
                    self.status = format!(
                        "downloaded update to {} but couldn't open it: {e}",
                        path.display()
                    );
                }
            },
            Err(e) => self.status = format!("couldn't download update: {e}"),
        }
    }
}

impl eframe::App for GoblinApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.close_confirmed {
            if self.pending_recovery.is_some() {
                // Closing with the recovery prompt still up: keep the
                // autosave so it's offered again next launch.
            } else if self.is_dirty() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.pending_action = Some(PendingAction::Close);
                ctx.request_repaint();
            } else {
                clear_autosave();
            }
        }
        self.update_window_title(ctx);

        if let Some(recovered) = self.pending_recovery.clone() {
            let mut recover = false;
            let mut discard = false;
            egui::Window::new("Recover previous session?")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.label(
                        "Found an autosaved pattern from a previous session (a crash, force-quit, \
                         or just forgetting to hit Save before closing). Recover it, or discard it \
                         and start fresh?",
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Recover").clicked() {
                            recover = true;
                        }
                        if ui.button("Discard").clicked() {
                            discard = true;
                        }
                    });
                });
            if recover {
                self.push_history(self.dsl_source.clone());
                self.dsl_source = recovered;
                self.recompile_from_dsl();
                self.pending_recovery = None;
            } else if discard {
                self.pending_recovery = None;
                self.show_new_pattern = true;
            }
            // Nothing else renders underneath while this is up - the
            // person needs to make this call before touching anything
            // else, since "Discard" and continuing to edit are
            // indistinguishable to the rest of the app otherwise.
            return;
        }

        self.poll_update_check();
        self.poll_update_download();

        let undo_pressed =
            ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Z) && !i.modifiers.shift);
        let redo_pressed = ctx.input(|i| {
            i.modifiers.command
                && ((i.key_pressed(egui::Key::Z) && i.modifiers.shift)
                    || i.key_pressed(egui::Key::Y))
        });
        // A focused text field (the DSL box, a name field...) handles
        // Ctrl+Z itself; also undoing the whole pattern on the same
        // keypress would undo twice.
        let shortcuts_live = !ctx.wants_keyboard_input() && self.pending_action.is_none();
        if shortcuts_live && undo_pressed {
            self.undo();
        }
        if shortcuts_live && redo_pressed {
            self.redo();
        }
        let save_pressed =
            ctx.input(|i| i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::S));
        if self.pending_action.is_none() && save_pressed {
            self.save();
        }

        self.show_unsaved_prompt(ctx);

        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(!self.history.is_empty(), egui::Button::new("\u{21b6} Undo")).clicked() {
                    self.undo();
                }
                if ui.add_enabled(!self.future.is_empty(), egui::Button::new("\u{21b7} Redo")).clicked() {
                    self.redo();
                }
                ui.separator();

                if ui.button("New...").clicked() {
                    self.request(PendingAction::New, ctx);
                }
                if ui.button("Open...").clicked() {
                    self.request(PendingAction::Open, ctx);
                }
                if ui.button("Save").on_hover_text("Ctrl+S").clicked() {
                    self.save();
                }
                if ui.button("Save As...").clicked() {
                    self.save_as();
                }
                let file_label = ui.label(if self.is_dirty() {
                    format!("{} (unsaved changes)", self.display_name())
                } else {
                    self.display_name()
                });
                if let Some(path) = &self.current_file {
                    file_label.on_hover_text(path.display().to_string());
                }
                ui.separator();

                if ui.button("Export SVG...").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("SVG", &["svg"])
                        .set_file_name(&self.export_svg_path)
                        .save_file()
                    {
                        self.export_svg_path = path.display().to_string();
                        self.export_svg();
                    }
                }
                if ui
                    .add_enabled(self.graph.is_some(), egui::Button::new("Export OBJ..."))
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Wavefront OBJ", &["obj"])
                        .set_file_name(&self.export_obj_path)
                        .save_file()
                    {
                        self.export_obj_path = path.display().to_string();
                        self.export_obj();
                    }
                }
                if ui
                    .add_enabled(
                        self.colorwork.is_some() || self.xstitch.is_some(),
                        egui::Button::new("Export legend..."),
                    )
                    .on_hover_text("Colorwork: hex/name legend for the current colors. Cross stitch: floss key and shopping list.")
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Text", &["txt"])
                        .set_file_name(&self.export_legend_path)
                        .save_file()
                    {
                        self.export_legend_path = path.display().to_string();
                        self.export_legend();
                    }
                }
                if ui
                    .add_enabled(self.colorwork.is_some() || self.graph.is_some() || self.xstitch.is_some(), egui::Button::new("Export PDF..."))
                    .on_hover_text("Multi-page tiled printable chart with a legend (and, for chart crafts, the color key and shopping list).")
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("PDF", &["pdf"])
                        .set_file_name(&self.export_pdf_path)
                        .save_file()
                    {
                        self.export_pdf_path = path.display().to_string();
                        self.export_pdf();
                    }
                }
                ui.label("Print cell size:");
                ui.add(
                    egui::DragValue::new(&mut self.print_cell_size_in)
                        .range(0.1..=1.0)
                        .speed(0.01)
                        .suffix(" in"),
                );
                ui.label("Page:");
                ui.radio_value(&mut self.print_page_size, crate::print::PageSize::US_LETTER, "Letter");
                ui.radio_value(&mut self.print_page_size, crate::print::PageSize::A4, "A4");
                ui.label("Margin:");
                ui.add(
                    egui::DragValue::new(&mut self.print_margin_in)
                        .range(0.1..=2.0)
                        .speed(0.01)
                        .suffix(" in"),
                );
                if ui
                    .add_enabled(self.colorwork.is_some() || self.graph.is_some() || self.xstitch.is_some(), egui::Button::new("Print..."))
                    .on_hover_text("Opens the pattern as a PDF in your default viewer, ready to print from there.")
                    .clicked()
                {
                    self.print_chart();
                }

                ui.separator();
                let checking = self.update_check_rx.is_some();
                if ui
                    .add_enabled(!checking, egui::Button::new(if checking { "Checking..." } else { "Check for Updates" }))
                    .clicked()
                {
                    self.start_update_check(true);
                }
            });
        });

        if self.show_update_dialog {
            if let Some(info) = self.update_available.clone() {
                let mut open = true;
                let asset = crate::update::pick_asset(&info.assets).cloned();
                egui::Window::new("Update available")
                    .collapsible(false)
                    .resizable(false)
                    .open(&mut open)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .show(ctx, |ui| {
                        ui.label(format!(
                            "Version {} is available - you have {}.",
                            info.version,
                            env!("CARGO_PKG_VERSION")
                        ));
                        if asset.is_none() {
                            ui.small("No installer found for this platform in the release assets - use \"Open release page\" instead.");
                        }
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui.button("Open release page").clicked() {
                                let _ = opener::open(&info.html_url);
                                self.show_update_dialog = false;
                            }
                            let download_enabled = asset.is_some() && !self.update_downloading;
                            let label = if self.update_downloading { "Downloading..." } else { "Download & Install" };
                            if ui
                                .add_enabled(download_enabled, egui::Button::new(label))
                                .clicked()
                            {
                                if let Some(asset) = asset.clone() {
                                    self.update_downloading = true;
                                    self.update_download_rx = Some(crate::update::download_async(asset));
                                    self.status = "downloading update...".to_string();
                                }
                            }
                            if ui.button("Later").clicked() {
                                self.show_update_dialog = false;
                            }
                        });
                    });
                if !open {
                    self.show_update_dialog = false;
                }
            }
        }

        if self.show_new_pattern {
            if let Some((craft, start)) = new_pattern::show(ctx, &mut self.show_new_pattern) {
                self.start_new_pattern(craft, start);
            }
        }

        // Any grid craft (cross stitch, beads, diamond painting...) uses
        // the chart editor rather than crochet's grid/3D views.
        let is_chart = self.xstitch.is_some();
        let craft_lower = self.craft.label().to_lowercase();
        egui::TopBottomPanel::top("view_tabs").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(self.craft.label()).strong());
                ui.separator();
                if is_chart {
                    ui.selectable_value(&mut self.view_mode, ViewMode::Grid, "\u{2716} Chart");
                } else {
                    ui.selectable_value(&mut self.view_mode, ViewMode::Grid, "\u{1F9F6} Grid");
                    ui.selectable_value(&mut self.view_mode, ViewMode::Viewport3D, "\u{1F9CA} 3D");
                }
                ui.selectable_value(
                    &mut self.view_mode,
                    ViewMode::Dsl,
                    if is_chart {
                        "\u{1F4DD} Source"
                    } else {
                        "\u{1F4DD} DSL"
                    },
                );
                ui.selectable_value(
                    &mut self.view_mode,
                    ViewMode::ImageImport,
                    "\u{1F5BC} Image import",
                );
                ui.selectable_value(&mut self.view_mode, ViewMode::TextImport, "\u{1F524} Text");
                if is_chart {
                    ui.selectable_value(
                        &mut self.view_mode,
                        ViewMode::Materials,
                        "\u{1F9FE} Materials",
                    );
                }
            });
        });

        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(&self.status);
                if let Some(state) = &self.xstitch {
                    let c = &state.chart;
                    let (w_in, h_in) = c.finished_size_in();
                    ui.separator();
                    let (_, cells) = c.craft.cell_word();
                    ui.label(format!(
                        "{} x {} grid, {} {cells}, {} colors - {w_in:.1} x {h_in:.1} in",
                        c.width,
                        c.height,
                        c.total_stitches(),
                        c.palette.len(),
                    ));
                }
                if let Some(g) = &self.graph {
                    let report = abyssal_thread_layout::summarize_tension(g);
                    ui.separator();
                    ui.label(format!(
                        "{} stitches, {} rounds - {} normal / {} loose / {} stretched",
                        g.stitch_count(),
                        g.round_count(),
                        report.normal,
                        report.loose,
                        report.stretched,
                    ));
                }
                if !self.compile_warnings.is_empty() {
                    ui.separator();
                    let n = self.compile_warnings.len();
                    ui.colored_label(
                        egui::Color32::from_rgb(200, 140, 0),
                        format!("\u{26a0} {n} warning{}", if n == 1 { "" } else { "s" }),
                    )
                    .on_hover_text(self.compile_warnings.join("\n"));
                }
            });
        });

        match self.view_mode {
            ViewMode::Dsl => {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.heading(if is_chart {
                        "Chart source (.cgp)"
                    } else {
                        "DSL"
                    });
                    let response = ui.add(
                        egui::TextEdit::multiline(&mut self.dsl_source)
                            .desired_rows(30)
                            .code_editor(),
                    );
                    if response.gained_focus() {
                        self.dsl_focus_snapshot = Some(self.dsl_source.clone());
                    }
                    if ui.button("Apply DSL \u{2192} graph").clicked() {
                        if let Some(prev) = self.dsl_focus_snapshot.take() {
                            if prev != self.dsl_source {
                                self.push_history(prev);
                            }
                        }
                        self.recompile_from_dsl();
                    }
                    ui.separator();
                    if is_chart {
                        return;
                    }
                    ui.collapsing("Custom stitch builder (DEF)", |ui| {
                        if let Some(def_line) = def_builder::show(ui, &mut self.def_builder) {
                            self.push_history(self.dsl_source.clone());
                            self.dsl_source = format!("{def_line}{}", self.dsl_source);
                            self.recompile_from_dsl();
                        }
                    });
                });
            }
            ViewMode::Viewport3D => {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.heading("3D inspection");
                        ui.checkbox(&mut self.viewport.shaded, "Shaded");
                        if ui.button("Reset view").clicked() {
                            self.viewport = viewport::ViewportState::default();
                        }
                    });
                    if let Some(clicked) = viewport::show(
                        ui,
                        self.graph.as_ref(),
                        &mut self.viewport,
                        &self.selected_nodes,
                    ) {
                        self.selected_nodes = vec![clicked];
                    }
                });
            }
            ViewMode::ImageImport => {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.heading(if is_chart {
                        format!("Convert a picture into a {craft_lower} chart")
                    } else {
                        "Convert a picture into a colorwork chart".to_string()
                    });
                    if let Some(payload) =
                        image_import::show(ui, &mut self.image_import, self.craft)
                    {
                        self.load_color_grid(payload);
                    }
                });
            }
            ViewMode::TextImport => {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.heading(if is_chart {
                        format!("Type words into a {craft_lower} chart")
                    } else {
                        "Type words into a colorwork chart".to_string()
                    });
                    if let Some(payload) = text_import::show(ui, &mut self.text_import, self.craft)
                    {
                        self.load_color_grid(payload);
                    }
                });
            }
            ViewMode::Materials => {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.heading("Materials");
                    match &self.xstitch {
                        Some(state) => crossstitch_grid::show_materials(ui, &state.chart),
                        None => {
                            ui.label("Materials lists are for chart crafts (cross stitch, beads, diamond painting...).");
                        }
                    }
                });
            }
            ViewMode::Grid if self.xstitch.is_some() => {
                let mut modified = false;
                egui::CentralPanel::default().show(ctx, |ui| {
                    if let Some(state) = &mut self.xstitch {
                        modified = crossstitch_grid::show(ui, state);
                    }
                });
                if modified {
                    self.sync_dsl_from_xstitch();
                }
            }
            ViewMode::Grid => {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let mut colorwork_modified = false;
                    if self.colorwork.is_some() {
                        ui.heading("Colorwork grid editor");
                        if let Some(state) = &mut self.colorwork {
                            colorwork_modified =
                                colorwork_grid::show(ui, state, &mut self.recent_colors);
                        }
                    } else {
                        ui.heading("Grid editor");
                        ui.label("Click a cell to edit it, right-click to delete, + to append.");
                        let def_names = self.grid.def_derived_names();
                        if !def_names.is_empty() {
                            egui::Frame::none()
                                .fill(egui::Color32::from_rgb(90, 70, 20))
                                .inner_margin(6.0)
                                .show(ui, |ui| {
                                    ui.colored_label(
                                        egui::Color32::from_rgb(255, 210, 120),
                                        format!(
                                            "\u{26a0} This pattern uses custom stitch(es) [{}] \
                                             (italicized cells below). Editing anything in this \
                                             grid flattens them to raw stitches the moment you \
                                             save - their DEF: definitions stay intact, but no \
                                             round will invoke them by name anymore. Edit the DSL \
                                             tab directly instead if you want to keep using them.",
                                            def_names.join(", "),
                                        ),
                                    );
                                });
                        }
                        ui.horizontal(|ui| {
                            ui.label("Gauge (sts/rows per 4in):");
                            let sts_resp = ui.add(
                                egui::DragValue::new(&mut self.shaped_gauge_sts_per_4in)
                                    .range(1.0..=200.0)
                                    .speed(0.1),
                            );
                            let rows_resp = ui.add(
                                egui::DragValue::new(&mut self.shaped_gauge_rows_per_4in)
                                    .range(1.0..=200.0)
                                    .speed(0.1),
                            );
                            ui.separator();
                            ui.label("Relax iterations:");
                            let relax_resp = ui.add(
                                egui::DragValue::new(&mut self.shaped_relax_iterations)
                                    .range(0..=500),
                            );
                            // Recompiling means a full layout_ring -> relax
                            // -> analyze_tension pass - cheap for a quick
                            // click/keyboard edit, but a *drag* gesture
                            // fires `changed()` on every pixel of pointer
                            // movement, which used to mean one full pass
                            // per pixel. `commit_after_drag` only fires
                            // once, when the drag actually stops (a plain
                            // click/type-and-tab edit still applies right
                            // away, since it was never "dragged" at all).
                            if commit_after_drag(&sts_resp)
                                || commit_after_drag(&rows_resp)
                                || commit_after_drag(&relax_resp)
                            {
                                self.recompile_from_dsl();
                            }
                        });
                        if let Some(action) = grid::show(
                            ui,
                            &self.grid,
                            &self.selected_nodes,
                            &mut self.edit_target,
                            &mut self.recent_colors,
                        ) {
                            match action {
                                grid::GridAction::Select(nodes) => self.selected_nodes = nodes,
                                other => {
                                    self.grid.apply(other);
                                    self.sync_dsl_from_grid();
                                }
                            }
                        }
                    }
                    // Deliberately outside the borrow of `self.colorwork`
                    // above (which ends at that `if let` block's closing
                    // brace) rather than calling `self.sync_dsl_from_colorwork()`
                    // from inside it, so this doesn't depend on subtle
                    // borrow-checker/NLL reasoning to compile.
                    if colorwork_modified {
                        self.sync_dsl_from_colorwork();
                    }
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::file_stem_for;

    #[test]
    fn file_stem_keeps_ordinary_names() {
        assert_eq!(file_stem_for(Some("Pepe hoop")), "Pepe hoop");
        assert_eq!(file_stem_for(Some("granny-square_2")), "granny-square_2");
    }

    #[test]
    fn file_stem_replaces_path_and_reserved_characters() {
        assert_eq!(file_stem_for(Some("a/b\\c:d")), "a_b_c_d");
        assert_eq!(file_stem_for(Some("  hat  ")), "hat");
    }

    #[test]
    fn file_stem_falls_back_for_empty_names() {
        assert_eq!(file_stem_for(None), "pattern");
        assert_eq!(file_stem_for(Some("")), "pattern");
        assert_eq!(file_stem_for(Some("///")), "pattern");
    }
}
