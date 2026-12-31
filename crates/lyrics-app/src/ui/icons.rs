use eframe::egui;

pub(crate) fn ribbon_icon(ui: &mut egui::Ui, name: &str, size: f32, tint: egui::Color32) {
    ui.add(icon_image(name, size, tint));
}

pub(crate) fn icon_image(name: &str, size: f32, tint: egui::Color32) -> egui::Image<'static> {
    let bytes: &'static [u8] = match name {
        "save" => include_bytes!("../../../../assets/icons/save.svg"),
        "save-plus" => include_bytes!("../../../../assets/icons/save-plus.svg"),
        "undo" => include_bytes!("../../../../assets/icons/undo-2.svg"),
        "redo" => include_bytes!("../../../../assets/icons/redo.svg"),
        "sun" => include_bytes!("../../../../assets/icons/sun.svg"),
        "moon" => include_bytes!("../../../../assets/icons/moon.svg"),
        "file-plus" => include_bytes!("../../../../assets/icons/file-plus.svg"),
        "folder-open" => include_bytes!("../../../../assets/icons/folder-open.svg"),
        "folder-plus" => include_bytes!("../../../../assets/icons/folder-plus.svg"),
        "home" => include_bytes!("../../../../assets/icons/home.svg"),
        "arrow-left" => include_bytes!("../../../../assets/icons/arrow-left.svg"),
        "info" => include_bytes!("../../../../assets/icons/info.svg"),
        "log-out" => include_bytes!("../../../../assets/icons/log-out.svg"),
        "layout-grid" => include_bytes!("../../../../assets/icons/layout-grid.svg"),
        "layout-grid-plus" => include_bytes!("../../../../assets/icons/layout-grid-plus.svg"),
        "settings" => include_bytes!("../../../../assets/icons/settings.svg"),
        "search" => include_bytes!("../../../../assets/icons/search.svg"),
        "scan-search" => include_bytes!("../../../../assets/icons/scan-search.svg"),
        "file-sliders" => include_bytes!("../../../../assets/icons/file-sliders.svg"),
        "list-music" => include_bytes!("../../../../assets/icons/list-music.svg"),
        "chevrons-up-down" => include_bytes!("../../../../assets/icons/chevrons-up-down.svg"),
        "guitar" => include_bytes!("../../../../assets/icons/guitar.svg"),
        "printer" => include_bytes!("../../../../assets/icons/printer.svg"),
        "user-plus" => include_bytes!("../../../../assets/icons/user-plus.svg"),
        "user-minus" => include_bytes!("../../../../assets/icons/user-minus.svg"),
        "globe" => include_bytes!("../../../../assets/icons/globe.svg"),
        "wand-sparkles" => include_bytes!("../../../../assets/icons/wand-sparkles.svg"),
        "plus" => include_bytes!("../../../../assets/icons/plus.svg"),
        "square-pen" => include_bytes!("../../../../assets/icons/square-pen.svg"),
        "square-text-align-top-center" => {
            include_bytes!("../../../../assets/icons/square-text-align-top-center.svg")
        }
        "square-text-align-middle-center" => {
            include_bytes!("../../../../assets/icons/square-text-align-middle-center.svg")
        }
        "square-text-align-bottom-center" => {
            include_bytes!("../../../../assets/icons/square-text-align-bottom-center.svg")
        }
        "square-text-align-none" => {
            include_bytes!("../../../../assets/icons/square-text-align-none.svg")
        }
        "import" => include_bytes!("../../../../assets/icons/import.svg"),
        "export" => include_bytes!("../../../../assets/icons/export.svg"),
        "eye" => include_bytes!("../../../../assets/icons/eye.svg"),
        "eye-off" => include_bytes!("../../../../assets/icons/eye-off.svg"),
        "trash" => include_bytes!("../../../../assets/icons/trash.svg"),
        "lock" => include_bytes!("../../../../assets/icons/lock.svg"),
        "lock-open" => include_bytes!("../../../../assets/icons/lock-open.svg"),
        "x" => include_bytes!("../../../../assets/icons/x.svg"),
        "monitor-play" => include_bytes!("../../../../assets/icons/monitor-play.svg"),
        "presentation" => include_bytes!("../../../../assets/icons/presentation.svg"),
        "copy" => include_bytes!("../../../../assets/icons/copy.svg"),
        "qr-code" => include_bytes!("../../../../assets/icons/qr-code.svg"),
        _ => include_bytes!("../../../../assets/icons/settings.svg"),
    };
    let svg = std::str::from_utf8(bytes)
        .unwrap_or_default()
        .replace("currentColor", "#FFFFFF");
    egui::Image::from_bytes(format!("bytes://lucide-{name}.svg"), svg.into_bytes())
        .fit_to_exact_size(egui::vec2(size, size))
        .tint(tint)
}

#[cfg(test)]
mod tests {
    #[test]
    fn svg_template_replaces_current_color_with_white() {
        let svg = std::str::from_utf8(include_bytes!("../../../../assets/icons/file-sliders.svg"))
            .expect("icon SVG should be UTF-8")
            .replace("currentColor", "#FFFFFF");

        assert!(!svg.contains("currentColor"));
        assert!(svg.contains("#FFFFFF"));
    }
}
