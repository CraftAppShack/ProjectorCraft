#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod arrangement;
mod beamer_process;
mod fonts;
mod i18n;
mod native_dialog;
mod settings;
mod theme;
mod time_format;
mod ui;

use eframe::{NativeOptions, egui};

use crate::app::{APP_NAME, ProjectorCraftApp};

fn main() -> eframe::Result {
    let icon = load_svg_icon(include_str!("../../../assets/logo.svg"));
    if std::env::args().any(|arg| arg == beamer_process::BEAMER_CLI_FLAG) {
        return beamer_process::run_standalone_beamer(icon);
    }
    let options = NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 780.0])
            .with_min_inner_size([900.0, 620.0])
            .with_title(APP_NAME)
            .with_app_id("ProjectorCraft")
            .with_icon(icon),
        ..Default::default()
    };

    eframe::run_native(
        APP_NAME,
        options,
        Box::new(|cc| Ok(Box::new(ProjectorCraftApp::new(cc)))),
    )
}

fn load_svg_icon(svg: &str) -> egui::IconData {
    let Ok(tree) = resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default()) else {
        return fallback_icon();
    };
    let size = tree.size();
    let width = 256;
    let height = 256;
    let Some(mut pixmap) = tiny_skia::Pixmap::new(width, height) else {
        return fallback_icon();
    };
    let scale_x = width as f32 / size.width();
    let scale_y = height as f32 / size.height();
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale_x, scale_y),
        &mut pixmap.as_mut(),
    );

    egui::IconData {
        rgba: pixmap.data().to_vec(),
        width,
        height,
    }
}

fn fallback_icon() -> egui::IconData {
    egui::IconData {
        rgba: vec![0; 256 * 256 * 4],
        width: 256,
        height: 256,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logo_svg_produces_a_nonempty_icon() {
        let icon = load_svg_icon(include_str!("../../../assets/logo.svg"));

        assert_eq!(icon.width, 256);
        assert_eq!(icon.height, 256);
        assert!(icon.rgba.iter().any(|channel| *channel != 0));
    }
}
