use crate::models_host::{b64, request_with_messages, ChatMessage, ModelAction, ModelReply};
use crate::release_plugins::enabled_package;
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::rand::{SecureRandom, SystemRandom};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

const MAX_IMAGE: usize = 8 * 1024 * 1024;
const MAX_PREVIEW: usize = 128 * 1024;
const INVALID: &str = "Выберите изображение PNG, JPEG или WebP до 8 МБ.";
const MISSING: &str = "Изображение недоступно. Прикрепите его заново.";
const STORAGE: &str = "Не удалось сохранить изображение. Проверьте место на диске.";

fn image_directory(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_local_data_dir()
        .map(|root| root.join("plugins").join("workspaces").join("chat"))
        .map_err(|_| STORAGE.into())
}

fn mime(bytes: &[u8]) -> Result<&'static str, String> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Ok("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Ok("image/jpeg")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Ok("image/webp")
    } else {
        Err(INVALID.into())
    }
}

fn store(root: &Path, bytes: &str, preview: &str) -> Result<String, String> {
    let original = b64(bytes, MAX_IMAGE).ok_or(INVALID)?;
    let thumbnail = b64(preview, MAX_PREVIEW).ok_or(INVALID)?;
    mime(&original)?;
    mime(&thumbnail)?;
    fs::create_dir_all(root).map_err(|_| STORAGE)?;
    let mut random = [0u8; 16];
    SystemRandom::new().fill(&mut random).map_err(|_| STORAGE)?;
    let id = format!("{:032x}", u128::from_be_bytes(random));
    for (ext, data) in [("bin", original), ("thumb", thumbnail)] {
        let mut temp = tempfile::NamedTempFile::new_in(root).map_err(|_| STORAGE)?;
        temp.write_all(&data).map_err(|_| STORAGE)?;
        temp.persist_noclobber(root.join(format!("{id}.{ext}")))
            .map_err(|_| STORAGE)?;
    }
    Ok(id)
}

fn read_image(root: &Path, id: &str, preview: bool) -> Result<Vec<u8>, String> {
    if id.len() != 32
        || !id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(MISSING.into());
    }
    let (extension, limit) = if preview {
        ("thumb", MAX_PREVIEW)
    } else {
        ("bin", MAX_IMAGE)
    };
    let path = root.join(format!("{id}.{extension}"));
    if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= limit as u64) {
        return Err(MISSING.into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|_| MISSING)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| MISSING)?;
    if bytes.len() > limit {
        return Err(INVALID.into());
    }
    mime(&bytes)?;
    Ok(bytes)
}

#[tauri::command]
pub async fn release_image_store(
    app: AppHandle,
    bytes: String,
    preview: String,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        enabled_package(&app, "chat")?;
        store(&image_directory(&app)?, &bytes, &preview)
    })
    .await
    .map_err(|_| STORAGE)?
}

#[tauri::command]
pub async fn release_image_preview(app: AppHandle, id: String) -> Result<String, String> {
    enabled_package(&app, "chat")?;
    Ok(STANDARD.encode(read_image(&image_directory(&app)?, &id, true)?))
}

#[tauri::command]
pub async fn release_model_request(
    app: AppHandle,
    provider: Option<String>,
    consumer: Option<String>,
    action: ModelAction,
    server: String,
    model: Option<String>,
    messages: Option<Vec<ChatMessage>>,
    images: Option<Vec<String>>,
) -> Result<ModelReply, String> {
    let provider = provider.as_deref().unwrap_or("models");
    let source = enabled_package(&app, provider)?;
    if !source.sidebar.as_ref().map_or(provider == "models", |ui| {
        ui.provides.iter().any(|s| s == "completion")
    }) {
        return Err("Подключите поставщика моделей в настройках.".into());
    }
    if matches!(action, ModelAction::Reply) {
        let consumer = consumer.as_deref().ok_or("Не выбран получатель ответа.")?;
        let target = enabled_package(&app, consumer)?;
        if !target
            .sidebar
            .as_ref()
            .map_or(matches!(consumer, "chat" | "memory"), |ui| {
                ui.uses.iter().any(|s| s == "completion")
            })
        {
            return Err("Доступ к модели не запрошен этим плагином.".into());
        }
    }
    let ids = images.unwrap_or_default();
    if !ids.is_empty()
        && (ids.len() > 4
            || !matches!(action, ModelAction::Reply)
            || consumer.as_deref() != Some("chat"))
    {
        return Err("К сообщению чата можно прикрепить до четырёх изображений.".into());
    }
    let mut urls = Vec::new();
    for id in ids {
        let raw = read_image(&image_directory(&app)?, &id, false)?;
        urls.push(format!(
            "data:{};base64,{}",
            mime(&raw)?,
            STANDARD.encode(raw)
        ));
    }
    request_with_messages(
        action,
        &server,
        model.as_deref(),
        messages.as_deref(),
        &urls,
    )
    .await
}

#[cfg(test)]
#[path = "../../../tests/native-release-actions.rs"]
mod tests;
