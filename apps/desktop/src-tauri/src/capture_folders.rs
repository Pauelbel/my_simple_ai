use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;

#[derive(Clone, Copy)]
pub(super) enum CaptureFolder {
    Screenshots,
    Videos,
}

impl CaptureFolder {
    fn settings_file(self, app: &AppHandle) -> Result<PathBuf, String> {
        let name = match self {
            Self::Screenshots => "screenshots-folder.json",
            Self::Videos => "videos-folder.json",
        };
        Ok(app
            .path()
            .app_data_dir()
            .map_err(|e| e.to_string())?
            .join(name))
    }

    pub(super) fn resolve(self, app: &AppHandle) -> Result<PathBuf, String> {
        let path = match fs::read(self.settings_file(app)?) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string())?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => match self {
                Self::Screenshots => app
                    .path()
                    .picture_dir()
                    .or_else(|_| app.path().document_dir())
                    .map_err(|e| e.to_string())?
                    .join("My Simple AI")
                    .join("Скриншоты"),
                Self::Videos => app
                    .path()
                    .video_dir()
                    .map_err(|e| e.to_string())?
                    .join("My Simple AI"),
            },
            Err(error) => return Err(error.to_string()),
        };
        fs::create_dir_all(&path).map_err(|e| e.to_string())?;
        Ok(path)
    }

    pub(super) async fn choose(self, app: AppHandle) -> Result<Option<PathBuf>, String> {
        tauri::async_runtime::spawn_blocking(move || {
            let title = match self {
                Self::Screenshots => "Папка для скриншотов",
                Self::Videos => "Папка для видеозаписей",
            };
            let mut dialog = app.dialog().file().set_title(title);
            if let Ok(current) = self.resolve(&app) {
                dialog = dialog.set_directory(current);
            }
            let Some(selected) = dialog.blocking_pick_folder() else {
                return Ok(None);
            };
            let selected = selected.into_path().map_err(|e| e.to_string())?;
            if !selected.is_dir() {
                return Err("Выберите существующую папку.".into());
            }
            super::write_app_json(&self.settings_file(&app)?, &selected)
                .map_err(|e| e.to_string())?;
            Ok(Some(selected))
        })
        .await
        .map_err(|e| e.to_string())?
    }

    pub(super) fn open(self, app: &AppHandle) -> Result<(), String> {
        let directory = self.resolve(app)?;
        let windows = std::env::var_os("WINDIR").ok_or("Проводник Windows недоступен.")?;
        Command::new(Path::new(&windows).join("explorer.exe"))
            .arg(directory)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}
