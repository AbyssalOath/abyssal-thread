//! Descriptions for the widgets the app draws itself (swatches, the chart
//! and grid canvases, the 3D view), so screen readers can name them.
//! egui's own widgets describe themselves; anything made with
//! `allocate_exact_size` + painting needs one of these.

use eframe::egui;

/// A clickable color swatch: "Black, selected" and so on.
pub fn swatch(response: &egui::Response, name: &str, selected: bool) {
    let name = name.to_string();
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, &name)
    });
}

/// A swatch for a plain RGB color, named after the nearest common color.
pub fn rgb_swatch(response: &egui::Response, rgb: [u8; 3], selected: bool) {
    let name = format!(
        "{} (#{:02x}{:02x}{:02x})",
        abyssal_thread_export::nearest_color_name(rgb),
        rgb[0],
        rgb[1],
        rgb[2]
    );
    swatch(response, &name, selected);
}

/// A drawing surface (chart, grid, 3D view) with a description of what's
/// in it and how to use it.
pub fn canvas(response: &egui::Response, description: String) {
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, &description));
}
