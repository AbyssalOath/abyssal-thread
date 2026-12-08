# Changelog

All notable changes to this project are documented here. Format loosely
follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

## [0.4.0] - 2026-12-08

### Added
- **Corner-to-corner (C2C) crochet.** In a crochet colorwork grid, choose
  *Worked as: Corner to corner (C2C)*. Sizes are counted in tiles, the
  diagonal row under the pointer is outlined with its row and tile
  number, and the pattern gets written C2C instructions: where to
  increase and decrease, then each diagonal row's tile colors (odd rows
  read up, even rows down), starting from the bottom-right or
  bottom-left corner. The choice is saved in the pattern file
  (`COLORGRID: 30x20 C2C`).
- **Written color counts for row-worked colorwork** (graphgan /
  tapestry): "Row 1 (from right): 5 A, 3 B, 22 A". Choose whether row 1
  is the bottom or top row, which side it starts from, and flat (turning)
  or in the round. Shown under *Written instructions* in the Grid tab,
  with Copy and Export, and added to the PDF and the legend export.
- **Line, Rectangle and Ellipse tools** in the chart editor (L, R, O) and
  the crochet grid: drag with a live preview, Shift for straight lines,
  squares and circles, outline or *Filled*, mirroring respected, one undo
  step per shape.
- **Text tool** (T / *Text...*) in both editors: type words, pick a
  bundled font, bold/italic, line height in squares and thickness, then
  place the lettering like a paste. Only the letters are drawn; the
  squares around them are left alone.
- **Picture adjustments** when converting a picture: brightness,
  contrast, saturation and trimming each edge, with Reset. The adjusted
  picture is what the editors re-render from when you resize later.
- **Dithering** for picture conversion (*Shading*: Flat, Dithered,
  Pattern) in every craft, including when re-rendering from the Grid tab
  or chart editor.
- **Compare color counts**: thumbnails of the picture at several color
  counts; click one to use it.

### Changed
- Very large pictures are scaled to 2048 px on their long side when
  loaded (charts are at most a few hundred squares across), which keeps
  the adjustment sliders responsive.

### Fixed
- Patterns with more than 26 colors no longer reuse letters in the color
  legend and PDF key (after Z come AA, AB, ...).

## [0.3.0] - 2026-12-07

### Fixed
- **Save after Open now saves to the opened file.** Previously Save kept
  writing to `pattern.cgp` in the folder the app was started from.
- The crash-recovery autosave moved from the temp directory (wiped on
  reboot on many Linux distros) to the per-user data directory. An
  autosave left in the old location by an earlier version is still
  offered for recovery.
- Ctrl+Z / Ctrl+Y no longer also undo the whole pattern while typing in
  a text field.

### Added
- Unsaved-changes tracking: the window title shows the file name with a
  `*` when there are unsaved changes, and New, Open and closing the
  window ask whether to save first. Ctrl+S saves.

- **Menu bar** (File / Edit / View / Help) with keyboard shortcuts shown
  next to each item: Ctrl+N, Ctrl+O, Ctrl+S, Ctrl+Shift+S, Ctrl+P,
  Ctrl+Q, Ctrl+Z, Ctrl+Y (Cmd on macOS). A slim row next to the view tabs
  keeps Undo, Redo, Save and Print one click away.
- **Print & PDF dialog** with paper size, margins and chart square size
  (with mm readouts) and a live chart page count, replacing the print
  controls that sat in the toolbar.
- **Settings remembered between launches:** window size and position,
  print settings, crochet gauge and relax passes.
- **Recent files:** File > Open Recent, and a "Recent patterns" list in
  the New Pattern picker.
- **About window** and Help menu links to the user guide and the issue
  tracker.
- **A new look:** a dark theme taken from the app icon (near-black, plum
  greys, thread-red accent), with rounded corners and roomier spacing.
  Text colors are checked against WCAG AA contrast in a test.
- **Example patterns** for cross stitch, knitting, quilting and fuse beads
  in `examples/`, with a test that opens every example.

- **Select, copy, cut and paste** in the chart editor (every chart craft):
  a Select tool to drag out a rectangle, then Copy (Ctrl+C), Cut (Ctrl+X),
  Delete, Flip left/right, Flip top/bottom and Rotate; Ctrl+V pastes a
  piece that follows the pointer until you click (Shift+click to stamp
  again). Part stitches, backstitch and knots come along, flipped and
  rotated correctly, and pasting into another pattern adds any colors it's
  missing. Ctrl+A selects the whole chart, Esc clears the selection.
- **Select, copy and paste on the crochet colorwork grid** too (Select
  mode): copy, cut, paste, delete, flip and rotate, with the same
  shortcuts. Crochet cells always hold a color, so Cut and Delete leave
  the background (the grid's most-used color). Pasting into a filet chart
  snaps colors to block or space.
- **Edit menu** entries for Copy, Cut, Paste, Delete, Flip, Rotate and
  Select all, for whichever grid or chart is open.
- **Eyedropper:** a Pick tool in the chart editor and a Pick color mode in
  the crochet grid select the color you click; Alt+click does it from any
  tool.
- **Replace and merge colors:** right-click a color for "Replace with" /
  "Merge into" the selected color, across full and part stitches,
  backstitch and knots (chart editor) or every cell (crochet grid).
- **Mirror drawing** left/right and/or top/bottom in both editors, with
  the center lines shown. Mirrored half stitches lean the other way.
- **Zoom and pan:** Ctrl+scroll zooms around the pointer, middle-drag or
  Space+drag moves around, plus Fit and 100% buttons and a zoom readout,
  in both editors. The crochet grid could not zoom at all before; the
  chart editor can now zoom out further for big charts.
- **Tool shortcuts** in the chart editor: D draw, F fill, E erase, I pick,
  S select, B backstitch, K knot (shown in each tool's tooltip).
- **Stitching mode** for every chart craft: the "Mark done" tool (M)
  marks squares you've finished (click or drag; right-click unmarks),
  shades them with a tick, and shows a progress bar plus done/total for
  each color. "Mark color done", "Unmark color" and "Clear all marks"
  work on whole colors. Progress is saved in the `.cgp` file as `DONE:`
  lines, so it travels with the pattern and Undo works on it. Restitching
  a square clears its mark. OXS can't hold progress; saving as `.oxs`
  says so.
- **Highlight color:** dims every square that doesn't use the selected
  color, to find what's left to stitch in it.
- **UK crochet terms** (View > Crochet Terms): the grid editor, printed
  shaped patterns and filet instructions name stitches the UK way (US sc
  = UK dc, hdc = htr, dc = tr, tr = dtr). The DSL keeps US abbreviations.
- **Metric units** (View > Units): finished sizes in cm and gauges per
  10 cm in the crochet grid, the picture and text import screens, the
  knitting gauge and quilt square size. Fabric counts stay per inch.
- **Pattern language help:** a cheat sheet beside the DSL / chart source
  editor; errors now name the line, say what was expected and suggest a
  fix, with the line highlighted and a "Go to line" button; an unknown
  stitch name (a typo or a UK name) gets a warning with a suggestion
  instead of silently becoming a generic custom stitch.
- **User guide** for using the app (`docs/USER_GUIDE.md`), opened from
  Help > User Guide.
- **Screen reader support** (AccessKit): menus, buttons and fields are
  announced by Orca, Narrator/NVDA and VoiceOver. The chart, the crochet
  grid, the 3D view and the color swatches describe themselves too.
- **Flatpak packaging** in `flatpak/` (manifest, desktop entry, store
  listing), ready to submit to Flathub. The Flatpak build has no built-in
  updater and needs no network access.
- `docs/INSTALLING.md` (first-launch warnings on unsigned installers,
  verifying downloads) and `docs/RELEASING.md` (release steps, setting up
  the signing key).

### Security
- **The updater checks signatures.** "Download & Install" now opens a
  downloaded installer only if its minisign signature verifies against the
  key built into the app, for that exact file name and version. Otherwise
  the file is deleted and the release page is offered. Releases now
  include `.minisig` signatures and a `SHA256SUMS.txt`.

### Changed
- Right-clicking a crochet palette swatch opens a menu (replace, merge,
  remove) instead of removing the color straight away.
- Exports (PDF, SVG, legend, OBJ) default to the pattern's own name and
  folder instead of `chart.svg`/`pattern.pdf` in the working directory.
- View tabs use plain text labels instead of emoji, which some systems
  showed as empty boxes.
- Save on a never-saved pattern asks where to save, suggesting a file
  name from the pattern's name. Save As and Open start in the current
  file's folder.
- The toolbar shows the current file's name (full path on hover) instead
  of raw load/save paths.
- Opening a file or starting a new pattern clears undo history.
- Removed an unused second copy of `egui` (0.27) from the app's
  dependencies.

## [0.2.9] - 2026-09-26

### Added
- **Nine new crafts** alongside crochet: cross stitch, knitting, quilting,
  diamond painting, fuse beads, latch hook, Pixelhobby, pixel macrame and
  pixel art. A **New Pattern picker** (on launch, and via **New...** in
  the toolbar) chooses the craft and whether to start blank, from a
  picture, from text, or from a file. The craft is stored in the pattern,
  so opening a file always opens it in the right craft.
- **Chart editor** shared by every non-crochet craft: draw, fill and erase
  tools, zoom, symbols, a heavy line every 10 cells, hover readout,
  confetti cleanup ("merge specks smaller than N"), a color palette with
  catalog search and closest-color suggestions, and switching a chart to
  another craft with its colors re-matched. A **Materials** tab shows the
  design summary, color key, shopping list and (knitting/quilting) written
  instructions.
- **Picture and text import** for every chart craft, reusing the crochet
  resize + k-means pipeline, then matching colors to the craft's catalog
  by CIEDE2000, optionally leaving the background empty and removing
  confetti.
- **Color catalogs:** DMC and Anchor floss, Diamond Dotz drills, and
  Perler, Hama and Artkal beads (midi and mini). Crafts without a catalog
  use free colors named by nearest common color.
- **Cross stitch:** full, half, three-quarter and quarter stitches,
  backstitch, French knots, blended threads and per-floss strand counts;
  Aida counts and hoop sizing, including "size design to fit hoop"; skein
  estimates per physical thread.
- **Knitting:** colorwork charts at a separate stitch and row gauge (cells
  drawn wider than tall everywhere, yarn-weight presets), numbered row 1
  at the bottom and stitch 1 at the right, flat or in the round, with
  written row-by-row instructions and long-float / 3+-color row warnings.
- **Quilting:** pixel and half-square-triangle quilts in finished-square
  sizes, with a cutting list (HSTs made two at a time), yardage per
  fabric, backing, binding and batting, optional blocks, and row-by-row
  assembly.
- **Boards and packs:** fuse-bead pegboards and Pixelhobby baseplates
  (red board lines in the editor and PDF, board counts in the materials);
  bags of drills/beads with a spare allowance and Pixelhobby pixelsquares
  in the shopping list.
- **File formats:** `.oxs` (MacStitch / WinStitch / KXStitch) open and
  save for cross stitch and diamond painting, including part stitches,
  backstitch, knots, blends and row gauge; OXS items that aren't modeled
  (beads, daisy/bugle lines...) are reported on import rather than
  dropped silently. Every chart craft also saves as `.cgp` with a
  `CRAFT:` line.
- **Exports:** a chart-craft PDF (cover page with info, key and shopping
  list; tiled symbol-chart pages with center arrows; instructions pages),
  symbol SVG, PNG image, and a materials text file via "Export legend...".
- New `abyssal-thread-crossstitch` crate holding the chart model, craft
  profiles, catalogs and file formats; new dependency `roxmltree`
  (read-only XML, no dependencies of its own).

### Changed
- The app opens with the New Pattern picker instead of going straight to
  a blank crochet colorwork canvas (closing the picker still gives you
  that canvas; recovering an autosave skips the picker).
- Open/Save dialogs accept `.oxs` as well as `.cgp`; "Export OBJ..." is
  only enabled when there's a crochet stitch graph to export.
- `build` on the command line gives a clear error when handed a chart
  `.cgp` (it compiles crochet patterns only).

## [0.2.8] - 2026-09-21

### Added
- Self-updater: the app checks GitHub releases on startup (silently - no
  nagging when offline) and via "Check for Updates" in the toolbar, then
  offers to open the release page or download and run the right installer
  for your OS (`crates/app/src/update.rs`).
- Contributor wiki in `docs/wiki/` - crate-by-crate notes for learning the
  codebase.
- Ko-fi support link (README and `.github/FUNDING.yml`).

### Fixed
- Windows: the executable itself now carries the app icon (embedded via
  `build.rs`), so Explorer, the taskbar and "Apps & Features" no longer
  show a generic icon; the window icon is set at runtime too.

### Changed
- README install section rewritten around the prebuilt release installers.

### Security
- `rustls` 0.23.44 -> 0.23.45 to clear a `cargo audit` failure.

## [0.2.7] - 2026-09-13

### Added
- Filet crochet: a Filet mode in Image and Text import reduces a picture
  to blocks and spaces by brightness threshold (with invert), and the paint
  grid then shows the foundation chain count and written block/space row
  instructions, which are also exported as text and added to the PDF
  (`crates/export/src/filet.rs`).

## [0.2.6] - 2026-09-13

### Added
- Cross-platform installer packaging in the release workflow (Windows
  `.exe`/`.msi`, macOS `.dmg`, Linux `.AppImage`/`.deb`) and app icons.

### Fixed
- Running the app with no arguments (e.g. double-clicking it) opens the
  GUI instead of printing CLI usage and exiting.
- Windows: the installed app no longer opens a blank terminal window
  behind the GUI; `build ...` from a terminal still prints its output.

## [0.2.5] - 2026-09-10

### Added
- Raw-geometry mode for the DEF builder (`gui/def_builder.rs`): the DSL
  tab's point-and-click custom-stitch builder now covers both `DEF:`
  forms via a mode toggle, not just the alias form. Rather than a
  node/edge graph editor, it's a form - stitches are placed in order
  behind a running cursor-position list, and marking one relative/closing
  exposes an optional primary-parent override plus a list of extra
  closing-edge references (self/N-before/N-after) picked from that list
  instead of typed by hand as `%-N`. The assembled body is live-validated
  against the real `raw_def::parse_raw_def` parser and
  `looks_like_raw_body` classifier before "Insert" is enabled.

### Changed
- `.cargo/audit.toml`'s accepted-advisory list re-reviewed against the
  current RustSec advisory database - see "Security" below for what
  changed and what didn't.

### Security
- `RUSTSEC-2026-0187` (`lopdf` via `printpdf` 0.7) re-reviewed: `lopdf`
  0.42.0+ does fix the advisory, and `printpdf` 0.12.8 (current latest)
  does pull a fixed `lopdf` (`^0.44`) - a real upstream fix path exists
  now, unlike at 0.2.1. Still accepted rather than upgraded to this
  release, though - `printpdf` 0.7 -> 0.12 spans a real API rewrite
  (added `html`/`svg`/`azul-layout`-based rendering alongside the
  original drawing calls this codebase uses), and whether
  `print.rs`/`print_shaped.rs`'s specific low-level calls still work in a
  compatible form is unverified and needs a dedicated migration-plus-
  testing pass rather than a version bump. See ARCHITECTURE.md's TODO
  list.
- The other four accepted advisories (`derivative`, `instant`, `paste`,
  `ttf-parser` - all unmaintained, transitive, low-risk) re-checked with
  no change: still no patched version to move to.

## [0.2.1] - 2026-09-08

### Changed
- `printpdf` reverted to 0.7 after a 0.9.1 upgrade attempt turned out to
  fix nothing (0.9.1 still depends on the same vulnerable `lopdf` version)
  while requiring a real API migration - see "Security" below for how the
  underlying advisory is actually handled instead.
- `eframe`/`egui` bumped to 0.29.1, fixing `RUSTSEC-2026-0257`
  (`webbrowser` argument injection) for real. AccessKit (accessibility
  support) disabled as part of this bump rather than carried forward - see
  ARCHITECTURE.md's "Stubbed / TODO" for why.
- `.cargo/audit.toml` (moved from a repo-root `audit.toml`, which
  `cargo-audit` never actually reads - it only reads `.cargo/audit.toml`
  or `~/.cargo/audit.toml`). CI's `audit` job simplified back down to a
  plain `cargo audit` now that the file is where it'll actually be found,
  rather than duplicating the ignore list as `--ignore` flags in `ci.yml`.

### Fixed
- Updated `rand` to address an unsoundness issue with custom loggers using
  `rand::rng()`.
- `ci.yml` restored `fmt`/`clippy -D warnings`/`cargo-audit` as separate
  jobs and `libgtk-3-dev` in the Linux dependency install step - both had
  silently dropped out of the workflow file at some point despite
  ARCHITECTURE.md/README.md continuing to document them as enforced.

### Added
- Test coverage for the three features that shipped without it in 0.2.0:
  `print_shaped.rs` (`stitch_print_rgb` coverage, end-to-end PDF-generation
  smoke tests), `def_builder.rs` (name validation and DEF-line formatting
  pulled into pure, directly-testable functions), and `fonts.rs`
  (deterministic bundled-font-data checks plus environment-tolerant
  `font-kit` enumeration tests).
- Exercised the parser/eval safety limits (10,000-per-literal,
  500,000-total) against realistic large patterns: a 90,000-stitch
  multi-round pattern, a 499,900-stitch pattern right at the boundary, and
  300 custom-stitch invocations at scale - confirming they don't
  false-positive-reject legitimate large patterns, not just that they
  catch runaway ones.
- `LICENSE`, `SECURITY.md` (private vulnerability reporting via GitHub's
  advisory feature), a bug-report issue template
  (`.github/ISSUE_TEMPLATE/bug_report.md`), and `WHAT_TO_TEST.md` (a
  tester-facing "what to poke at" note, kept separate from the polished
  README).
- Package metadata (`description`, `repository`, `readme`, `keywords`,
  `categories`) in `Cargo.toml`.

### Security
- `RUSTSEC-2026-0187` (`lopdf` stack overflow via deeply-nested PDF
  objects, pulled in transitively through `printpdf` 0.7): accepted via a
  justified entry in `.cargo/audit.toml` rather than fixed. This app only
  *writes* PDFs from scratch (`print.rs`/`print_shaped.rs`) - nothing
  calls `lopdf::Document::load`/`load_mem` on file input, so the
  vulnerable (parsing-only) code path isn't reachable through anything
  this codebase does. No upgrade path exists that fixes the advisory
  without an unverified, likely-incompatible `printpdf` rewrite-level
  migration (see "Changed" above and ARCHITECTURE.md's TODO list).

## [0.2.0] - 2026-09-08

### Added - GUI
- Shaped-pattern print/PDF export (`print_shaped.rs`): multi-page tiled
  PDF showing each stitch's abbreviation, colored by tension state or by
  an explicit per-stitch `~RRGGBB` color when set, with round-numbered
  axis labels (round 0 at the bottom, matching real working order rather
  than colorwork's top-down photo convention) and a tension/color key
  page. "Export PDF..."/"Print..." now work for both pattern modes.
- Point-and-click custom-stitch builder (`gui/def_builder.rs`) in the DSL
  tab - covers the alias form of `DEF:` (name + ordered list of stitches);
  the raw-geometry form still requires hand-written DSL.
- Full OS font enumeration for the Text tab (`font-kit`), alongside the
  existing bundled-family dropdown and manual "browse for a font file"
  option - three ways to pick a font now, not one.

## [0.1.0] - 2026-09-07

Initial release. Highlights:

### Added - core pipeline
- Text DSL (`.cgp`) for shaped crochet patterns: stitch counts, repeat
  groups, increase/decrease with correct parent-slot math, front/back
  loop-only and post modifiers, labels and `@attach` points, per-stitch
  `~RRGGBB` color.
- Custom stitches via `DEF:`, in two forms: plain-DSL aliases (with cycle
  detection) and CrochetPARADE-style raw stitch geometry (`%`/`%-N`/`%+N`
  self-reference and relative-attachment brackets, e.g. picots).
- `StitchGraph` (petgraph-backed) with parent/sequence edges, gauge-aware
  ring layout (`layout_ring`) for shaped patterns, flat-grid layout
  (`layout_flat_grid`) for colorwork, and an optional mass-spring
  relaxation pass (`layout::relax`) for asymmetric patterns.
- Tension-deviation analysis against a configurable gauge (stitches/rows
  per 4 inches).
- Standard US crochet-chart symbol SVG export (real "T" shapes with
  yarn-over tick marks for hdc/dc/tr, real branching/merging symbols for
  inc/dec, layered loop/post modifier marks) - not placeholder shapes.
- OBJ export for the 3D armature (Blender-importable).
- Colorwork mode: `COLORGRID:`/`ROW` DSL block, k-means color
  quantization with farthest-point seeding, colored SVG chart + text
  legend export (nearest-match color names), and multi-page tiled
  print-ready PDF export (US Letter or A4, configurable margin).

### Added - GUI
- Five synchronized views: point-and-click Grid editor (auto-switching
  between shaped-stitch and colorwork paint-grid modes), 3D viewport,
  raw DSL text, Image Import, and Text-to-pattern.
- Image import: exact or aspect-locked resize, gauge-based sizing
  (stitches or desired finished size in inches), re-render-from-source on
  resize.
- Text-to-pattern: bundled font families (regular/bold/italic/bold-italic,
  embedded via `include_bytes!`), per-line-centered rendering, shares the
  image-import pipeline end to end.
- Shared "recently used colors" strip between the colorwork palette and
  the shaped grid's per-stitch color picker.
- Undo/redo (in-memory, DSL-text snapshots).
- Autosave and crash recovery: the live pattern is continuously autosaved;
  a non-empty autosave from a previous session is offered back on next
  launch.
- Accessibility: grid cells carry a combined hover tooltip (tension state,
  color hex, custom-stitch origin) as a text fallback for the
  background-color/text-color tension/yarn-color encoding.
- Debounced gauge/relax controls: a drag gesture triggers one recompile on
  release rather than one per pixel dragged.

### Added - round-trip fidelity & diagnostics
- `StitchNode`/`GridCell` track `def_origin` (which `DEF` produced a
  stitch, if any). The Grid tab surfaces this as a banner, per-cell
  styling/tooltip, and a specific status-bar note the moment an edit
  flattens a custom stitch to raw stitches on save.
- `StitchGraph::warnings` surfaces non-fatal issues (currently: a raw
  `DEF` body's out-of-range `%-N`/`%+N`/`@N` reference) via CLI stderr and
  a hoverable indicator in the GUI status bar, instead of silently
  dropping the affected attachment edge with no trace.

### Added - safety & hardening
- Parse-time cap on any single stitch-count/repeat-`*N` literal (10,000),
  and an eval-time cap on total pattern stitch count (500,000) that also
  catches compounding multiplications (a `DEF` body's own repeat times a
  large invocation count) that individually stay under the literal cap -
  both return a clear parse error instead of hanging or exhausting memory.
- `imageimport::resize_preserving_aspect` guards against a degenerate
  (0-width/0-height) source image, which would otherwise divide by zero
  and (via Rust's saturating float-to-int cast) silently attempt a
  multi-billion-pixel resize instead of failing cleanly.

### Added - project infrastructure
- CI (`.github/workflows/ci.yml`): `cargo test --workspace`,
  `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --
  -D warnings`, and a `cargo-audit` check against the RustSec advisory
  database, on every push and PR.
- Release automation (`.github/workflows/release.yml`): tagged (`v*`)
  builds for Windows/macOS/Linux.
- `ARCHITECTURE.md` for implementation details, separated from the
  now-visitor-focused `README.md`.

### Known gaps (at the time of this release, see ARCHITECTURE.md for the
current list)
- No LICENSE file yet (added in 0.2.1).
- Shaped-pattern PDF/print export doesn't exist yet (added in 0.2.0).
- No point-and-click `DEF`-authoring UI (partially added in 0.2.0 - alias
  form only; raw-geometry form still has none).
- Font selection is a small curated bundle only, no OS font enumeration
  (enumeration added in 0.2.0).
- No test coverage for `print_shaped.rs`/`def_builder.rs`/`fonts.rs`
  (these didn't exist yet at 0.1.0; coverage added alongside them in 0.2.1
  once they did).
