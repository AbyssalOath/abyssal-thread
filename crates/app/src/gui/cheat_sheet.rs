//! The quick reference shown beside the DSL / chart source editor, and
//! the error line highlighting for that editor.

use super::locale;
use eframe::egui;
use std::sync::Arc;

/// One row of the reference: what to type, and what it does.
fn entry(ui: &mut egui::Ui, code: &str, meaning: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::Label::new(egui::RichText::new(code).monospace().strong()).selectable(true));
        ui.label(meaning);
    });
}

/// The crochet DSL reference.
pub fn crochet(ui: &mut egui::Ui) {
    let terms = locale::terms();
    ui.label("Each line is one round (or row). Stitches are separated by commas.");
    ui.add_space(4.0);
    ui.strong("Stitches");
    let uk = terms == abyssal_thread_core::CrochetTerms::Uk;
    for us in ["ch", "ss", "sc", "hdc", "dc", "tr", "inc", "dec"] {
        let name = terms.name(us).unwrap_or_default();
        let shown = terms.abbrev(us);
        let meaning = if uk && shown != us {
            format!("{name} (UK {shown})")
        } else {
            name.to_string()
        };
        entry(ui, us, &meaning);
    }
    if uk {
        ui.weak("Write stitches with US abbreviations here; the grid and printouts show UK names.");
    }
    ui.add_space(4.0);
    ui.strong("Counts and repeats");
    entry(ui, "6sc", "six of a stitch");
    entry(ui, "sc, inc", "one after another");
    entry(ui, "(sc, inc) * 6", "repeat a group 6 times");
    ui.add_space(4.0);
    ui.strong("Loops and posts");
    entry(ui, "flo.sc  blo.sc", "front / back loop only");
    entry(ui, "fpost.dc  bpost.dc", "front / back post");
    ui.add_space(4.0);
    ui.strong("Color");
    entry(ui, "6sc~ff0000", "stitches in a color (hex rrggbb)");
    ui.add_space(4.0);
    ui.strong("Attaching elsewhere");
    entry(ui, "top!, sc", "label the next stitch \"top\"");
    entry(ui, "@top, sc", "work the next stitch into it");
    ui.add_space(4.0);
    ui.strong("Your own stitches");
    entry(ui, "DEF: shell = 3dc", "define once, at the top");
    entry(ui, "2shell", "then use it like any stitch");
    ui.add_space(4.0);
    ui.strong("Other lines");
    entry(ui, "PATTERN: name", "the pattern's name");
    entry(ui, "# note", "a comment, ignored");
    ui.add_space(6.0);
    ui.strong("Example: a ball");
    ui.add(
        egui::Label::new(
            egui::RichText::new(
                "PATTERN: ball\n6sc\n(inc) * 6\n(sc, inc) * 6\n18sc\n18sc\n(sc, dec) * 6\n(dec) * 6",
            )
            .monospace(),
        )
        .selectable(true),
    );
    ui.weak("Colorwork grids (COLORGRID and ROW lines) are written by the app - paint them in the Grid tab.");
}

/// The chart (.cgp) reference.
pub fn chart(ui: &mut egui::Ui) {
    ui.label("Charts are usually edited in the Chart tab; this is the same chart as text.");
    ui.add_space(4.0);
    ui.strong("Setup");
    entry(ui, "CRAFT: cross-stitch", "or knitting, quilt, fuse-beads, diamond-painting, latch-hook, pixelhobby, pixel-macrame, pixel-art");
    entry(
        ui,
        "FABRIC: 14 ffffff",
        "count (cells per inch) and background color",
    );
    entry(
        ui,
        "BOARD: 29x29",
        "pegboard / baseplate size (bead crafts)",
    );
    entry(
        ui,
        "THREAD 1: DMC 310 000000 X 2 Black",
        "brand, code, color, symbol, strands, name",
    );
    entry(
        ui,
        "THREAD 2: CUSTOM - ff66aa O 2 Pink",
        "a color not from a catalog",
    );
    ui.add_space(4.0);
    ui.strong("The grid");
    entry(ui, "XSTITCH: 4x2", "width x height");
    entry(
        ui,
        "ROW 1: . 1 1 .",
        "one number per square: a THREAD, or . for empty",
    );
    ui.add_space(4.0);
    ui.strong("Part stitches (column row, from 1)");
    entry(ui, "HALF: 1 1 / 2", "half stitch, / or \\");
    entry(ui, "SPLIT: 4 1 \\ 1 .", "two three-quarter triangles");
    entry(
        ui,
        "QUARTER: 2 2 . 1 . 2",
        "quarters: top-left, top-right, bottom-left, bottom-right",
    );
    ui.add_space(4.0);
    ui.strong("On the grid lines (from 0, .5 allowed)");
    entry(ui, "BACK: 0 0 2.5 1 1", "backstitch x1 y1 x2 y2 thread");
    entry(ui, "KNOT: 1.5 0.5 2", "French knot x y thread");
    ui.add_space(4.0);
    ui.strong("Extras");
    entry(
        ui,
        "BLEND 1: DMC 3865 f9f7f1 Winter White",
        "blend a second thread into THREAD 1",
    );
    entry(ui, "BSSTRANDS 1: 1", "strands for THREAD 1's backstitch");
    entry(
        ui,
        "DONE: 3 1-5 9",
        "squares marked done in row 3 (stitching mode)",
    );
    entry(ui, "# note", "a comment, ignored");
}

/// A layouter for the source editor that tints line `error_line`
/// (1-based) so the problem is easy to spot.
pub fn layouter(
    error_line: Option<usize>,
) -> impl FnMut(&egui::Ui, &str, f32) -> Arc<egui::Galley> {
    move |ui: &egui::Ui, text: &str, wrap_width: f32| {
        let font = egui::TextStyle::Monospace.resolve(ui.style());
        let color = ui.visuals().text_color();
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = wrap_width;
        let plain = egui::TextFormat::simple(font.clone(), color);
        // At most three sections (before, the error line, after) - a big
        // chart's source has thousands of lines.
        let (before, line, after) = split_at_line(text, error_line);
        job.append(before, 0.0, plain.clone());
        if !line.is_empty() {
            let mut marked = plain.clone();
            marked.background = super::theme::THREAD_DEEP;
            job.append(line, 0.0, marked);
        }
        job.append(after, 0.0, plain);
        ui.fonts(|f| f.layout_job(job))
    }
}

/// `text` split around 1-based `line` (including its newline): before,
/// the line itself, after. No line (or one past the end) leaves the
/// middle empty.
fn split_at_line(text: &str, line: Option<usize>) -> (&str, &str, &str) {
    let Some(line) = line.filter(|&l| l >= 1) else {
        return (text, "", "");
    };
    let mut start = 0;
    for (i, l) in text.split_inclusive('\n').enumerate() {
        if i + 1 == line {
            let end = start + l.len();
            return (&text[..start], &text[start..end], &text[end..]);
        }
        start += l.len();
    }
    (text, "", "")
}

/// Character index where 1-based `line` starts in `text`.
pub fn line_start(text: &str, line: usize) -> usize {
    text.split_inclusive('\n')
        .take(line.saturating_sub(1))
        .map(|l| l.chars().count())
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_start_counts_characters_not_bytes() {
        let text = "é1\nab\ncd";
        assert_eq!(line_start(text, 1), 0);
        assert_eq!(line_start(text, 2), 3);
        assert_eq!(line_start(text, 3), 6);
    }

    #[test]
    fn split_at_line_isolates_the_error_line() {
        assert_eq!(split_at_line("a\nb\nc", Some(2)), ("a\n", "b\n", "c"));
        assert_eq!(split_at_line("a\nb", Some(3)), ("a\nb", "", ""));
        assert_eq!(split_at_line("a", None), ("a", "", ""));
    }
}
