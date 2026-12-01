use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
};
use tauri::{AppHandle, Manager};

const BODY_LIMIT: usize = 32_000;

#[derive(Deserialize, Serialize)]
pub struct Metadata {
    name: String,
    description: String,
}

#[derive(Serialize)]
pub struct Summary {
    id: String,
    #[serde(flatten)]
    metadata: Metadata,
}

fn root(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?
        .join("skills"))
}

fn valid_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(index, byte)| {
            if [8, 13, 18, 23].contains(&index) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
}

fn skill_path(root: &Path, id: &str) -> Result<PathBuf, String> {
    if !valid_id(id) {
        return Err("Недопустимый идентификатор навыка.".into());
    }
    let directory = root.join(id);
    let file = directory.join("SKILL.md");
    for path in [root, &directory, &file] {
        match fs::symlink_metadata(path) {
            Ok(info) if info.file_type().is_symlink() => {
                return Err("Недопустимая папка навыка.".into())
            }
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(error.to_string())
            }
            _ => {}
        }
    }
    Ok(file)
}

fn valid_metadata(metadata: &Metadata) -> bool {
    (1..=80).contains(&metadata.name.trim().chars().count())
        && (1..=240).contains(&metadata.description.trim().chars().count())
        && !metadata
            .name
            .chars()
            .chain(metadata.description.chars())
            .any(char::is_control)
}

fn read_metadata(reader: &mut impl BufRead) -> Result<Metadata, String> {
    let malformed = "Не удалось прочитать метаданные SKILL.md.";
    let mut line = String::new();
    let mut next = || -> Result<String, String> {
        line.clear();
        reader
            .take(4096)
            .read_line(&mut line)
            .map_err(|error| error.to_string())?;
        if !line.ends_with('\n') {
            return Err(malformed.into());
        }
        Ok(line.trim_end_matches(['\r', '\n']).to_string())
    };
    if next()? != "---" {
        return Err(malformed.into());
    }
    let parse = |line: String, prefix| -> Result<String, String> {
        serde_json::from_str(line.strip_prefix(prefix).ok_or(malformed)?)
            .map_err(|_| malformed.into())
    };
    let metadata = Metadata {
        name: parse(next()?, "name: ")?,
        description: parse(next()?, "description: ")?,
    };
    if next()? != "---" || !valid_metadata(&metadata) {
        return Err(malformed.into());
    }
    Ok(metadata)
}

fn open_skill(root: &Path, id: &str) -> Result<BufReader<File>, String> {
    File::open(skill_path(root, id)?)
        .map(BufReader::new)
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn list_skills(app: AppHandle) -> Result<Vec<Summary>, String> {
    let root = root(&app)?;
    let entries = match fs::read_dir(&root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.to_string()),
    };
    let mut skills = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        let Some(id) = entry
            .file_name()
            .into_string()
            .ok()
            .filter(|id| valid_id(id))
        else {
            continue;
        };
        if let Ok(metadata) =
            open_skill(&root, &id).and_then(|mut reader| read_metadata(&mut reader))
        {
            skills.push(Summary { id, metadata });
        }
    }
    skills.sort_by(|left, right| {
        left.metadata
            .name
            .to_lowercase()
            .cmp(&right.metadata.name.to_lowercase())
            .then(left.id.cmp(&right.id))
    });
    Ok(skills)
}

#[tauri::command]
pub fn read_skill(app: AppHandle, id: String) -> Result<String, String> {
    read_body(open_skill(&root(&app)?, &id)?)
}

fn read_body(mut reader: impl BufRead) -> Result<String, String> {
    read_metadata(&mut reader)?;
    let mut body = String::new();
    reader
        .take(BODY_LIMIT as u64 + 3)
        .read_to_string(&mut body)
        .map_err(|error| error.to_string())?;
    let body = body
        .strip_prefix("\r\n")
        .or_else(|| body.strip_prefix('\n'))
        .unwrap_or(&body);
    if body.len() > BODY_LIMIT {
        return Err("Текст навыка слишком длинный.".into());
    }
    Ok(body.to_string())
}

#[tauri::command]
pub fn save_skill(
    app: AppHandle,
    id: String,
    metadata: Metadata,
    body: String,
) -> Result<(), String> {
    write_skill(&root(&app)?, &id, &metadata, &body)
}

fn write_skill(root: &Path, id: &str, metadata: &Metadata, body: &str) -> Result<(), String> {
    if !valid_metadata(metadata) {
        return Err("Укажите имя и короткое описание навыка в одну строку.".into());
    }
    if body.trim().is_empty() || body.len() > BODY_LIMIT {
        return Err("Добавьте инструкции объёмом до 32 КБ.".into());
    }
    let path = skill_path(root, id)?;
    let directory = path.parent().ok_or("Недопустимая папка навыка.")?;
    fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    let mut temporary =
        tempfile::NamedTempFile::new_in(directory).map_err(|error| error.to_string())?;
    let name = serde_json::to_string(metadata.name.trim()).map_err(|error| error.to_string())?;
    let description =
        serde_json::to_string(metadata.description.trim()).map_err(|error| error.to_string())?;
    write!(
        temporary,
        "---\nname: {name}\ndescription: {description}\n---\n\n{body}"
    )
    .map_err(|error| error.to_string())?;
    temporary.persist(path).map_err(|error| error.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skill_markdown_round_trips_and_can_be_replaced() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let id = "32b946df-abc0-4b9e-88fc-153b75ef8838";
        let mut metadata = Metadata {
            name: "Проверка «Поиск»".into(),
            description: "Для поиска: форма и кнопка \"Найти\"".into(),
        };
        let body = "\n# Матрица поиска\n\n- Пример.\n";
        write_skill(root, id, &metadata, body).unwrap();
        let file = root.join(id).join("SKILL.md");
        assert!(fs::read_to_string(file).unwrap().starts_with("---\nname: "));
        let saved = read_metadata(&mut open_skill(root, id).unwrap()).unwrap();
        assert_eq!(saved.name, metadata.name);
        assert_eq!(saved.description, metadata.description);
        assert_eq!(read_body(open_skill(root, id).unwrap()).unwrap(), body);

        metadata.name = "Новый заголовок".into();
        let max_body = "x".repeat(BODY_LIMIT);
        write_skill(root, id, &metadata, &max_body).unwrap();
        assert_eq!(read_body(open_skill(root, id).unwrap()).unwrap(), max_body);
        assert!(write_skill(root, "../escape", &metadata, body).is_err());
    }
}
