//! Cross-stitch charts: the chart model (`chart`), DMC/Anchor floss catalogs and
//! perceptual color matching (`threads`, `color`), `.oxs` and `.cgp`
//! file formats (`oxs`, `cgp`), and SVG/materials-list export (`export`).
//! See `chart`'s module doc for why this is its own model rather than a
//! crochet `ColorGrid`.

pub mod cgp;
pub mod chart;
pub mod clip;
pub mod color;
pub mod export;
pub mod knit;
pub mod oxs;
pub mod profile;
pub mod quilt;
pub mod shapes;
pub mod threads;

pub use cgp::{is_chart_source, parse_cgp, to_cgp};
pub use chart::{
    Backstitch, BlendThread, Chart, Corner, Diagonal, Fabric, Floss, Knot, Partial, Progress,
    ShoppingItem, Usage,
};
pub use clip::{Clip, Region};
pub use oxs::{parse_oxs, to_oxs, OxsImport};
pub use profile::GridCraft;
pub use shapes::{shape_cells, Shape};
pub use threads::Catalog;
