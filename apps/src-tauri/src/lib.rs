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
#[cfg(feature = "models-host")]
mod plugin_worker;
#[cfg(feature = "models-host")]
mod release_actions;
#[cfg(feature = "models-host")]
mod release_plugins;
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
    let builder = tauri::Builder::default();
    #[cfg(windows)]
    let builder = builder.plugin(
        tauri::plugin::Builder::<tauri::Wry, ()>::new("workspace-navigation")
            .on_navigation(|_, url| {
                tauri::is_dev()
                    || (url.scheme() == "http"
                        && url.host_str() == Some("tauri.localhost")
                        && url.port().is_none())
                    || url.as_str() == "about:blank"
            })
            .build(),
    );
    #[cfg(feature = "models-host")]
    let builder = builder
        .manage(release_plugins::ReleasePlugins::default())
        .manage(plugin_worker::Workers::default())
        .register_uri_scheme_protocol("msa-plugin", |context, request| {
            release_plugins::release_asset(context.app_handle(), request)
        });
    builder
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
            // In a packaged Windows app the IPC fetch carries the WebView2 Origin.
            // Sandboxed plugin frames have an opaque origin and use only their MessagePort.
            #[cfg(windows)]
            if !tauri::is_dev()
                && invoke
                    .message
                    .headers()
                    .get("origin")
                    .and_then(|v| v.to_str().ok())
                    != Some("http://tauri.localhost")
            {
                return false;
            }
            #[cfg(feature = "models-host")]
            if invoke.message.command().starts_with("release_") {
                let handle: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool = tauri::generate_handler![
                    release_plugins::release_offers,
                    release_plugins::release_current,
                    release_plugins::release_install,
                    release_plugins::release_install_file,
                    release_plugins::release_enable,
                    release_plugins::release_remove,
                    plugin_worker::release_worker_call,
                    plugin_worker::release_worker_close,
                    release_actions::release_model_request,
                    release_actions::release_qa_demo,
                    release_actions::release_qa_project,
                ];
                return handle(invoke);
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
