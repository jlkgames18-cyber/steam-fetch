#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod games;
mod steam;
mod storage;
mod store;

use tauri_plugin_dialog::DialogExt;
use tokio::sync::oneshot;

#[tauri::command]
async fn pick_folder(app: tauri::AppHandle) -> Option<String> {
    let (tx, rx) = oneshot::channel();
    app.dialog().file().pick_folder(move |picked| {
        let _ = tx.send(picked);
    });
    rx.await
        .ok()
        .flatten()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.to_string_lossy().into_owned())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(steam::Downloads::default())
        .invoke_handler(tauri::generate_handler![
            store::parse_input,
            store::game_info,
            steam::start_download,
            steam::cancel_download,
            storage::get_settings,
            storage::set_settings,
            storage::get_library,
            storage::remove_game,
            games::find_executables,
            games::launch,
            games::open_target,
            pick_folder,
        ])
        .run(tauri::generate_context!())
        .expect("failed to start SteamDock");
}
