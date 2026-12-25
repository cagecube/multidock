// Without this, Windows opens a console next to the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod tray;
mod update;

use std::path::PathBuf;

use multidock_core::appimage;
use multidock_core::paths::Paths;
use tauri::{Manager, WindowEvent};

/// Shared by every command. The folder is opened once, at startup.
pub struct App {
    paths: Result<Paths, String>,
}

fn main() {
    tauri::Builder::default()
        // Must come first, so a second start only shows the open window.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| tray::show_window(app)))
        .plugin(tauri_plugin_dialog::init())
        .manage(App { paths: Paths::from_system().map_err(|error| error.to_string()) })
        .setup(|app| {
            tray::create(app.handle());
            // Puts an AppImage's command where terminals can use it.
            if let Ok(paths) = &app.state::<App>().paths {
                let _ = multidock(paths);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // With a tray icon, closing the window keeps the tray menu working.
            if let WindowEvent::CloseRequested { api, .. } = event
                && tray::exists(window.app_handle())
            {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::overview,
            commands::system,
            commands::create_account,
            commands::edit_account,
            commands::removal,
            commands::delete_account,
            commands::set_project,
            commands::start,
            commands::stop,
            commands::login_status,
            commands::set_key,
            commands::remove_key,
            commands::create_shortcut,
            commands::add_agent,
            commands::remove_agent,
            commands::save_settings,
            commands::check_update,
            commands::open_update_page,
        ])
        .run(tauri::generate_context!())
        .expect("Multidock could not open its window");
}

/// The `multidock` command, installed next to the app.
fn multidock(paths: &Paths) -> Result<PathBuf, String> {
    let name = format!("multidock{}", std::env::consts::EXE_SUFFIX);
    let found = std::env::current_exe()
        .ok()
        .map(|app| app.with_file_name(&name))
        .filter(|path| path.is_file())
        .or_else(|| which::which("multidock").ok())
        .ok_or_else(|| "The multidock command is missing. Install Multidock again.".to_string())?;
    if appimage::is_running() {
        return appimage::keep_command(paths, &found).map_err(|error| error.to_string());
    }
    Ok(found)
}
