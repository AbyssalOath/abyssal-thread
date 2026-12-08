# What to test

Thanks for trying this out. It's pre-1.0 and I'd rather hear about
something broken now than after a "real" release. A few specific things
worth poking at, roughly in order of "most likely to have rough edges":

- **The new crafts** (cross stitch, knitting, quilting, diamond painting,
  fuse beads, latch hook, Pixelhobby, pixel macrame, pixel art) are the
  newest and least-used part of the app - the most useful testing right
  now. For any of them, from the New Pattern picker:
  - **From picture:** does the chart look like the photo? Are the matched
    colors (DMC floss, Perler beads, drills...) believable? Try the
    "Remove specks" and "Leave background empty" settings.
  - **Edit in the chart editor:** draw, fill, erase, and the craft's own
    tools - cross stitch's half/3/4/1/4 stitches, backstitch (drag
    between grid points) and knots; quilting's triangle (HST) tool.
  - **Selecting and pasting:** with the Select tool (S), drag a
    rectangle, then copy/cut/paste (Ctrl+C/X/V), flip and rotate it -
    especially with part stitches or backstitch inside. Paste into a
    different pattern too.
  - **Mirror, eyedropper, replace color:** draw with mirroring on;
    Alt+click to pick up a color; right-click a color to replace or merge
    it. Ctrl+scroll to zoom and middle-drag to move around a big chart.
  - **Stitching mode:** pick "Mark done" (M) and mark squares as you
    stitch them - drag along a row, right-click to unmark, try "Mark color
    done" and the Highlight color checkbox. Save, close and reopen: is
    your progress still there?
  - **Materials tab and PDF:** do the shopping list amounts seem sane
    (skeins, bags, pixelsquares, quilt yardage)? Does the PDF print and
    line up across pages? For knitting and quilting, do the written
    instructions match the chart?
  - **Files:** save as `.cgp` and reopen; for cross stitch, open an
    `.oxs` from MacStitch/WinStitch/KXStitch (especially one with
    backstitch or part stitches) and save one back out.
  - **Knitting specifically:** set your real gauge and check the
    finished size and the chart's proportions; flip between flat and in
    the round and check the row directions.
- **Picture import (new):** load a photo, open *Adjust picture* and try
  brightness/contrast/saturation and trimming. Try *Shading: Dithered*
  and *Pattern* on a photo with skin or sky. Open *Compare color counts*
  and click a thumbnail. Send it to the editor and resize there - do the
  adjustments and shading carry over?
- **Shapes and text (new):** in the chart editor and the crochet grid,
  try Line (L), Rectangle (R) and Ellipse (O), with and without Shift,
  Filled, and mirroring; drag off the edge of the chart and let go. Then
  *Text...* (T): try small (5-8 squares) and big lettering, bold and
  italic, two lines. Is small text readable? Does one Undo remove a
  whole shape?
- **C2C and written color counts (new):** in a crochet colorwork grid,
  switch *Worked as* to Corner to corner (C2C). Point at squares: does
  the outlined diagonal and "C2C row N, tile k" match how you'd work it?
  Open *Written instructions* and check a few rows against the chart,
  from both starting corners, on a wide and a tall grid. Save, reopen:
  still C2C? For Rows, try bottom/top, right/left and flat/in the round.
  Print the PDF: are the instructions at the end, and do long rows wrap?
- **Build your own crochet pattern in the Grid tab** - shaped (type a stitch
  sequence) and colorwork (paint a grid) both. Does the 3D preview match
  what you'd actually expect the finished piece to look like?
- **UK terms and metric:** switch View > Crochet Terms to UK and View >
  Units to centimeters - do the grid editor, printouts and size readouts
  make sense? Are any inches left over?
- **The pattern language:** make a mistake on purpose in the DSL tab
  (`6sc 6sc`, a missing `)`, `scc`). Does the message tell you what to
  fix? Is the cheat sheet enough to write a small pattern from scratch?
- **Screen readers:** if you use one (Orca, NVDA, Narrator, VoiceOver),
  can you get around the menus, dialogs and settings? What isn't
  announced?
- **Crochet grid editing:** zoom (Ctrl+scroll), mirror drawing, Pick
  color, and Select mode (copy/cut/paste/flip/rotate). Does Cut leaving
  the most-used color behind feel right?
- **Import a photo** and turn it into a crochet colorwork chart. Try a photo with
  a small/rare accent color on a busy background - that's the case most
  likely to get lost.
- **Type text into the Text tab** and check it renders and centers the
  way you'd expect, especially with multiple lines of different lengths.
- **Print or export a PDF** of a colorwork pattern - check it actually
  prints in color, and that the page-to-page alignment (row/column
  numbers along the edges) makes sense when you tape pages together.
- **Force-quit or crash the app** mid-edit (sorry in advance), then
  relaunch - does the recovery prompt show up and actually recover what
  you were working on?
- **A pattern with a custom stitch (`DEF:`)** - check the round-trip
  warning shows up when you'd expect it to (editing the Grid tab should
  warn you it's about to flatten the custom stitch to raw stitches).
- **Anything that makes the app hang, freeze, or crash outright** -
  these are the highest-priority reports by far.

If something looks wrong, please open an issue (there's a template that'll
prompt you for the details that actually help - mainly your OS and the
craft and the pattern text/file that triggered it). Found something that looks like a
security issue rather than a regular bug? See [SECURITY.md](SECURITY.md)
instead of filing a public issue for it.

No pressure to test everything - even "I tried X and it worked fine" is
useful signal.
