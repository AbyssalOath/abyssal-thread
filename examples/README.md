# Example patterns

Open any of these from **File > Open...** (or **Open file...** in the New
Pattern picker). Every file here is checked by a test
(`bundled_examples_open` in `crates/app/src/gui/mod.rs`), so they always
open in the current version.

| File | Craft | What it shows |
|---|---|---|
| `sphere.cgp` | Crochet | Amigurumi ball: magic ring, increases and decreases, 3D preview |
| `shell_stitch.cgp` | Crochet | A custom stitch (`DEF: shell = 3dc`) |
| `motif_with_attachment.cgp` | Crochet | Labels, attachment points and a raw-geometry custom stitch |
| `cross_stitch_heart.cgp` | Cross stitch | DMC floss, three-quarter stitches and a backstitch outline on 14-count Aida |
| `knitting_diamond_band.cgp` | Knitting | Two-color stranded band with short floats; written instructions in Materials |
| `quilt_pinwheels.cgp` | Quilting | Half-square-triangle pinwheel blocks with a border; cutting list and yardage |
| `fuse_beads_mushroom.cgp` | Fuse beads | Perler midi beads on one pegboard; try switching to Hama or Artkal |

The crochet files also work with the command line:

```bash
cargo run -p abyssal-thread -- build examples/sphere.cgp --svg sphere.svg --tension
```
