use serde::Serialize;
use std::fs;
use std::path::Path;
use tauri::Manager;

#[cfg(all(test, windows, target_env = "gnu"))]
#[link(name = "resource")]
extern "C" {}

#[cfg(feature = "models-host")]
mod models_host;
mod notes;
mod updates;

fn write_app_json<T: Serialize + ?Sized>(file: &Path, value: &T) -> std::io::Result<()> {
    let directory = file.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(directory)?;
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    serde_json::to_writer(temporary.as_file_mut(), value)?;
    temporary.persist(file)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                if window.is_minimized().unwrap_or(false) {
                    let _ = window.unminimize();
                }
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_log::Builder::new().build())
        .manage(updates::PendingUpdate::default())
        .setup(|app| {
            if app.config().plugins.0.contains_key("updater") {
                app.handle()
                    .plugin(tauri_plugin_updater::Builder::new().build())?;
            }
            #[cfg(feature = "models-host")]
            app.manage(models_host::ModelsHost::default());
            app.manage(notes::initialize(app.handle())?);
            Ok(())
        })
        .invoke_handler(|invoke| {
            if invoke.message.webview().label() != "main" {
                return false;
            }
            #[cfg(feature = "models-host")]
            if invoke.message.command().starts_with("plugin_models_") {
                let handle: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool = tauri::generate_handler![
                    models_host::plugin_models_offer,
                    models_host::plugin_models_current,
                    models_host::plugin_models_install,
                    models_host::plugin_models_enable,
                    models_host::plugin_models_remove,
                    models_host::plugin_models_request,
                ];
                return handle(invoke);
            }
            let handle: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool = tauri::generate_handler![
                notes::list_library,
                notes::create_folder,
                notes::move_folder,
                notes::rename_folder,
                notes::trash_folder,
                notes::rename_note,
                notes::create_note,
                notes::read_note,
                notes::save_note,
                notes::delete_note,
                notes::get_notes_root,
                notes::pick_notes_root,
                notes::set_notes_root,
                updates::updates_enabled,
                updates::check_update,
                updates::download_update,
                updates::install_update,
            ];
            handle(invoke)
        })
        .run(tauri::generate_context!())
        .expect("Tauri application failed");
}
