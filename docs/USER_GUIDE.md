# Abyssal Thread user guide

Abyssal Thread is a free pattern studio for crochet and nine chart crafts:
cross stitch, knitting, quilting, diamond painting, fuse beads, latch hook,
Pixelhobby, pixel macrame and pixel art. This guide covers how to use it.
If you want to work on the code, see the [developer wiki](wiki/00-START-HERE.md).

- [Starting a pattern](#starting-a-pattern)
- [Chart crafts](#chart-crafts)
- [Stitching mode: tracking your progress](#stitching-mode-tracking-your-progress)
- [Crochet](#crochet)
- [The pattern language](#the-pattern-language)
- [Printing and exporting](#printing-and-exporting)
- [Files, saving and recovery](#files-saving-and-recovery)
- [Settings](#settings)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [Troubleshooting](#troubleshooting)

## Starting a pattern

**File > New Pattern** (Ctrl+N) opens the picker. Choose a craft, then how
to start:

- **Blank** - an empty chart or pattern to draw in.
- **From a picture** - turn a photo or drawing into a chart.
- **From text** - lettering, rendered in a font you choose.
- **Open a file** - a `.cgp` pattern, or an `.oxs` chart from
  MacStitch, WinStitch or KXStitch.

Your recent patterns are listed in the picker too, and under
**File > Open Recent**. The [`examples`](../examples/) folder has a
starter pattern for crochet, cross stitch, knitting, quilting and fuse
beads.

## Chart crafts

Every chart craft uses the same editor, in the **Chart** tab. The chart
fills the middle, and the panel on the left holds the pattern's size,
fabric or board, and its colors.

### Drawing tools

| Tool | Key | What it does |
|---|---|---|
| Draw / Full | D | Click or drag to place stitches (beads, drills...). Right-click removes. |
| Fill | F | Fills the connected area of one color. Right-click empties it. |
| Erase | E | Removes everything under the pointer. |
| Pick | I | Eyedropper: click a square to select its color. Alt+click does this from any tool. |
| Select | S | Drag a rectangle to copy, cut, move, flip or rotate. |
| Backstitch | B | Drag between grid points. Right-click a line to remove it. Cross stitch only. |
| Knot | K | Click a grid point for a French knot. Cross stitch only. |
| Mark done | M | Stitching mode - see below. |

Cross stitch also has half, three-quarter and quarter stitches. Quilting
has a **Triangle (HST)** tool for half-square triangles.

**Mirror left/right** and **Mirror top/bottom** repeat everything you draw
on the other side of the chart's center line.

### Moving around

- **Zoom:** Ctrl+scroll over the chart, or use the slider. **Fit** shows
  the whole chart, **100%** goes back to the normal size.
- **Pan:** drag with the middle mouse button, or hold Space and drag.
- **Symbols** turns the symbols in each square on or off.

### Selecting and pasting

With the Select tool (S), drag out a rectangle. Then:

- **Copy** (Ctrl+C), **Cut** (Ctrl+X) or **Delete** (Del).
- **Flip** it left/right or top/bottom, or **Rotate** it a quarter turn.
- **Paste** (Ctrl+V) - the piece follows the pointer until you click.
  Shift+click to stamp it again.
- **Ctrl+A** selects the whole chart; **Esc** clears the selection.

Part stitches, backstitch and knots come along with the selection. You can
paste into a different pattern; any colors it's missing are added.

### Colors

Click a color in the list to select it. Right-click a color to:

- **Replace with** the selected color, everywhere it's used.
- **Merge into** the selected color (replace, then remove it from the list).
- **Remove** it.
- Set strands, backstitch strands, or a **blend** with a second thread
  (cross stitch).

**Highlight color** dims every square that doesn't use the selected
color, so you can find the rest of it at a glance.

### Materials

The **Materials** tab lists what to buy: skeins of floss, bags of beads or
drills, pixelsquares, or quilt yardage with a cutting list. Knitting and
quilting also get written instructions.

## Stitching mode: tracking your progress

Pick **Mark done** (M) in the Chart tab while you work:

- Click or drag over the squares you've stitched to mark them done. They
  are shaded, with a tick.
- Right-click or right-drag to unmark.
- The bar above the chart shows how much is done, overall and for the
  selected color. Each color in the list shows its own count.
- **Mark color done** and **Unmark color** work on every square of the
  selected color; **Clear all marks** starts over.
- **Highlight color** pairs well with this: highlight the color you're
  stitching and mark it off as you go.

Progress is saved in the pattern file, so it travels with the pattern,
and Undo works on it. If you change what's in a square, its mark is
cleared, since it's a new stitch. **OXS files can't hold progress** - save
a `.cgp` copy if you want to keep it.

## Crochet

A crochet pattern is either:

- **Shaped** - amigurumi and other 3D pieces, written in the
  [pattern language](#the-pattern-language). The **3D** tab shows the
  piece, colored by how tight each stitch is. Green is normal, blue is
  loose and red is stretched, so you can spot shaping problems before you
  crochet them.
- **Colorwork** - a picture worked as a grid of colored stitches
  (graphgan, tapestry, C2C) - or **filet**, blocks and spaces. Paint it in
  the **Grid** tab. Filet patterns also get written row instructions.

### The Grid tab

For **shaped** patterns, each round is a row of stitch buttons. Click one
to change it, right-click to delete it, and use **+** to add one.

For **colorwork**, paint cells with the selected color. The tools match the
chart editor: Pick (eyedropper), Select (copy, cut, paste, flip, rotate),
mirror drawing, zoom and pan. Because every crochet cell holds a color,
Cut and Delete leave the grid's background color (its most-used color).

Set your **gauge** (stitches and rows per 4 in, or per 10 cm) so the
finished size is right. You can size a grid by stitch count or by the
finished size you want.

## The pattern language

Shaped crochet patterns are written as text in the **DSL** tab. A
**cheat sheet** sits beside the editor. Each line is one round:

```text
PATTERN: ball
6sc
(inc) * 6
(sc, inc) * 6
18sc
(sc, dec) * 6
(dec) * 6
```

| You type | It means |
|---|---|
| `ch ss sc hdc dc tr` | chain, slip stitch, single, half double, double, treble crochet (US names) |
| `inc`, `dec` | two stitches in one, two stitches together |
| `6sc` | six single crochet |
| `sc, inc` | stitches one after another |
| `(sc, inc) * 6` | repeat a group |
| `flo.sc`, `blo.sc` | front / back loop only |
| `fpost.dc`, `bpost.dc` | front / back post |
| `6sc~ff0000` | stitches in a color |
| `top!, sc` then `@top, sc` | label a stitch, then work into it later |
| `DEF: shell = 3dc` then `2shell` | your own stitch |
| `# note` | a comment |

The language always uses **US** abbreviations, even with UK terms switched
on (see [Settings](#settings)), because the same letters mean different
stitches in the two systems.

Press **Apply** to rebuild the pattern. If something's wrong, the message
under the editor names the line and says what it expected. The line is
highlighted, and **Go to line** puts the cursor on it. An unknown stitch
name, like a typo or a UK name, shows a warning with a suggestion.

## Printing and exporting

**File > Print** (Ctrl+P) opens the print dialog. Choose the paper size,
margins and chart square size, and it shows how many pages the chart will
take. **Print** opens the PDF in your PDF viewer, ready to print. **Save
PDF** keeps a copy. Big charts are split across pages with row and column
numbers on the edges, so the pages line up when taped together.

**File > Export** also offers:

- an **SVG chart**,
- a **legend / materials list**,
- a **3D model** (OBJ) of a shaped crochet piece,
- and, from the Chart tab, a **PNG** picture.

## Files, saving and recovery

- Patterns are saved as `.cgp` text files. Cross-stitch charts can also
  be saved as `.oxs` for other cross-stitch programs. OXS can't hold
  stitching progress.
- The window title shows a `*` while there are unsaved changes. New, Open
  and closing the window all ask before throwing changes away.
- The app keeps a crash-recovery copy of your work. If it closes
  unexpectedly, the next launch offers to bring your pattern back.

## Settings

The app remembers your window size, print settings, gauge and recent
files. From the **View** menu:

- **Crochet Terms: US or UK.** UK terms rename stitches in the grid
  editor, printouts and filet instructions: US sc is UK dc, hdc is htr,
  dc is tr, and tr is dtr. Patterns themselves don't change.
- **Units: inches or centimeters.** Metric shows finished sizes in cm and
  gauges per 10 cm. Fabric counts (14-count Aida and so on) stay per inch,
  as they're sold that way everywhere.

## Keyboard shortcuts

Use Cmd instead of Ctrl on macOS.

| Keys | Action |
|---|---|
| Ctrl+N | New pattern |
| Ctrl+O | Open |
| Ctrl+S | Save |
| Ctrl+Shift+S | Save as |
| Ctrl+P | Print |
| Ctrl+Z | Undo |
| Ctrl+Y or Ctrl+Shift+Z | Redo |
| Ctrl+Q | Quit |
| Ctrl+C / Ctrl+X / Ctrl+V | Copy / cut / paste a selection |
| Ctrl+A | Select all |
| Del | Delete the selection |
| Esc | Clear the selection |
| D F E I S B K M | Chart tools (draw, fill, erase, pick, select, backstitch, knot, mark done) |
| Alt+click | Pick the color under the pointer |
| Ctrl+scroll | Zoom |
| Middle-drag, Space+drag | Pan |

## Troubleshooting

- **Shortcuts don't work while typing.** Undo, copy and paste go to the
  text box while one has the cursor. Click the chart first.
- **My chart's colors look off.** Picture conversion picks the nearest
  colors from the thread or bead catalog. Try fewer colors, or **Remove
  specks**, or replace colors by hand (right-click a color).
- **Printed squares are the wrong size.** In your PDF viewer's print
  dialog, print at 100% / "actual size", not "fit to page".
- **Something else?** Use **Help > Report a Problem**. A pattern file that
  shows the problem helps a lot.
