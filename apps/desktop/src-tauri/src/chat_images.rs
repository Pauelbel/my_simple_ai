use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use tauri::{
    ipc::{InvokeBody, Request},
    AppHandle, Manager,
};

pub const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_IMAGES: usize = 4;

pub fn directory(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("chat-images"))
}

fn image_path(root: &Path, id: &str) -> Result<PathBuf, String> {
    if !id
        .strip_prefix("img-")
        .is_some_and(|name| name.len() == 20 && name.bytes().all(|b| b.is_ascii_alphanumeric()))
    {
        return Err("Некорректное вложение.".into());
    }
    Ok(root.join(id))
}

pub fn mime(bytes: &[u8]) -> Result<&'static str, String> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Ok("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Ok("image/jpeg")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Ok("image/webp")
    } else {
        Err("Выберите изображение PNG, JPEG или WebP.".into())
    }
}

#[tauri::command]
pub fn store_chat_image(app: AppHandle, request: Request<'_>) -> Result<String, String> {
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err("Не удалось получить изображение.".into());
    };
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err("Размер изображения превышает 8 МБ.".into());
    }
    mime(bytes)?;
    let root = directory(&app)?;
    fs::create_dir_all(&root).map_err(|_| "Не удалось создать папку вложений.")?;
    let mut file = tempfile::Builder::new()
        .prefix("img-")
        .rand_bytes(20)
        .tempfile_in(root)
        .map_err(|_| "Не удалось создать файл вложения.")?;
    file.write_all(bytes)
        .map_err(|_| "Не удалось записать вложение.")?;
    let (_, path) = file.keep().map_err(|_| "Не удалось сохранить вложение.")?;
    Ok(path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned())
}

pub fn read(root: &Path, id: &str) -> Result<Vec<u8>, String> {
    let path = image_path(root, id)?;
    let missing = "Не удалось прочитать сохранённое изображение.";
    if fs::metadata(&path).map_err(|_| missing)?.len() > MAX_IMAGE_BYTES as u64 {
        return Err("Размер сохранённого изображения превышает 8 МБ.".into());
    }
    fs::read(path).map_err(|_| missing.into())
}

pub fn discard_unused(root: &Path, history: &serde_json::Value, ids: Vec<String>) {
    let Some(chats) = history["all"]["chats"].as_array() else {
        return;
    };
    let mut unused: std::collections::HashSet<_> = ids.into_iter().collect();
    for chat in chats {
        let lists = std::iter::once(&chat["draftImages"]).chain(
            chat["messages"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|message| &message["images"]),
        );
        for image in lists.filter_map(|list| list.as_array()).flatten() {
            if let Some(id) = image["id"].as_str() {
                unused.remove(id);
            }
        }
    }
    for id in unused {
        if let Ok(path) = image_path(root, &id) {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn removing_a_draft_keeps_the_image_if_a_message_still_uses_it() {
        let dir = tempfile::tempdir().unwrap();
        let sent = "img-aaaaaaaaaaaaaaaaaaaa";
        let removed = "img-bbbbbbbbbbbbbbbbbbbb";
        let draft = "img-cccccccccccccccccccc";
        for id in [sent, removed, draft] {
            fs::write(dir.path().join(id), b"image").unwrap();
        }
        let history = json!({"all":{"chats":[{"messages":[{"images":[{"id":sent}]}],"draftImages":[{"id":draft}]}]}});
        discard_unused(
            dir.path(),
            &history,
            vec![sent.into(), removed.into(), draft.into()],
        );
        assert!(dir.path().join(sent).is_file());
        assert!(dir.path().join(draft).is_file());
        assert!(!dir.path().join(removed).exists());
        assert!(read(dir.path(), "../some-other-file").is_err());
    }
}
