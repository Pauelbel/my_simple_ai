use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf, sync::OnceLock};
use tauri::{AppHandle, Manager};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Registry {
    default_budget: u32,
    max_budget: u32,
    commands: Vec<Command>,
}

#[derive(Deserialize)]
struct Command {
    kind: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    budget: u32,
    disabled: Vec<String>,
}

impl Settings {
    pub(super) fn permits(&self, kind: &str) -> bool {
        registry()
            .commands
            .iter()
            .any(|command| command.kind == kind)
            && !self.disabled.iter().any(|disabled| disabled == kind)
    }
}

fn registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        serde_json::from_str(include_str!("../../../src/lib/browser-commands.json"))
            .expect("invalid browser command registry")
    })
}

fn settings_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?
        .join("browser-settings.json"))
}

fn validate(settings: &Settings, registry: &Registry) -> Result<(), String> {
    if !(1..=registry.max_budget).contains(&settings.budget)
        || settings.disabled.len() > registry.commands.len()
        || settings.disabled.iter().any(|kind| {
            !registry
                .commands
                .iter()
                .any(|command| command.kind == *kind)
        })
    {
        return Err("Недопустимые настройки команд браузера.".into());
    }
    Ok(())
}

#[tauri::command]
pub fn load_browser_settings(app: AppHandle) -> Result<Settings, String> {
    let registry = registry();
    match fs::read(settings_path(&app)?) {
        Ok(bytes) => {
            let settings = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
            validate(&settings, registry)?;
            Ok(settings)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Settings {
            budget: registry.default_budget,
            disabled: Vec::new(),
        }),
        Err(error) => Err(error.to_string()),
    }
}

#[tauri::command]
pub fn save_browser_settings(app: AppHandle, settings: Settings) -> Result<(), String> {
    validate(&settings, registry())?;
    crate::write_app_json(&settings_path(&app)?, &settings).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persisted_switches_gate_registered_commands() {
        let settings: Settings =
            serde_json::from_str(r#"{"budget":3,"disabled":["read","click"]}"#).unwrap();
        assert!(validate(&settings, registry()).is_ok());
        assert!(!settings.permits("click"));
        assert!(!settings.permits("read"));
        assert!(!settings.permits("javascript"));
        assert!(settings.permits("find"));
    }
}
