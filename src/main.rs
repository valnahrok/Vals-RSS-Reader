#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod db;
mod models;
mod services;
mod ui;

use gpui::prelude::*;
use gpui::{
    App, Bounds, Point, QuitMode, Size, TitlebarOptions, WindowBounds, WindowOptions, px, size,
};

use crate::db::Database;
use crate::services::i18n::APP_NAME;
use crate::ui::app::ValsRssApp;
use crate::ui::assets::{AppAssets, embedded_fonts};

#[cfg(windows)]
fn set_windows_app_user_model_id() {
    use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
    let id: Vec<u16> = crate::services::notifications::APP_USER_MODEL_ID
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(id.as_ptr());
    }
}

fn main() {
    #[cfg(windows)]
    set_windows_app_user_model_id();

    let db = Database::open_default().expect("Failed to initialize Vals RSS Reader database");
    let settings = db.settings();

    gpui_platform::application()
        .with_assets(AppAssets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            let _ = cx.text_system().add_fonts(embedded_fonts());

            let win_size = size(px(settings.window_width), px(settings.window_height));
            let bounds = match (settings.window_x, settings.window_y) {
                (Some(x), Some(y)) => Bounds::new(Point::new(px(x), px(y)), win_size),
                _ => Bounds::centered(None, win_size, cx),
            };

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some(APP_NAME.into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                window_min_size: Some(Size::new(px(800.0), px(550.0))),
                app_id: Some("valnahrok.valsrssreader".to_string()),
                ..Default::default()
            };

            let db_clone = db.clone();
            cx.open_window(options, move |window, cx| {
                cx.new(|cx| ValsRssApp::new(db_clone, window, cx))
            })
            .detach();

            cx.activate(true);
        });
}
