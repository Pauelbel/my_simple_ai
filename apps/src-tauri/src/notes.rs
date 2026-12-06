use crate::write_app_json;
use serde::Serialize;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;
use tauri::{Manager, State};
use tauri_plugin_dialog::DialogExt;
use walkdir::WalkDir;

pub(super) struct AppState {
    notes_root: Mutex<PathBuf>,
    pending_notes_root: Mutex<Option<PathBuf>>,
}

fn notes_settings_file(app: &tauri::AppHandle) -> tauri::Result<PathBuf> {
    Ok(app.path().app_data_dir()?.join("notes-root.json"))
}

#[tauri::command]
pub(super) fn get_notes_root(state: State<'_, AppState>) -> Result<PathBuf, String> {
    notes_root(&state)
}

#[tauri::command]
pub(super) async fn pick_notes_root(app: tauri::AppHandle) -> Result<Option<PathBuf>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(folder) = app
            .dialog()
            .file()
            .set_title("Папка для заметок")
            .blocking_pick_folder()
        else {
            return Ok(None);
        };
        let path = folder
            .into_path()
            .map_err(|error| error.to_string())?
            .canonicalize()
            .map_err(|error| error.to_string())?;
        if !path.is_dir() {
            return Err("Нужна существующая папка.".into());
        }
        let state = app.state::<AppState>();
        *state
            .pending_notes_root
            .lock()
            .map_err(|_| "Хранилище недоступно")? = Some(path.clone());
        Ok(Some(path))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub(super) fn set_notes_root(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    path: PathBuf,
) -> Result<(), String> {
    let mut pending = state
        .pending_notes_root
        .lock()
        .map_err(|_| "Хранилище недоступно")?;
    if pending.as_ref() != Some(&path)
        || !path.is_dir()
        || path.canonicalize().ok().as_ref() != Some(&path)
    {
        return Err("Выберите папку заново.".into());
    }
    let mut root = state
        .notes_root
        .lock()
        .map_err(|_| "Хранилище недоступно")?;
    write_notes_root(
        &notes_settings_file(&app).map_err(|error| error.to_string())?,
        &path,
    )
    .map_err(|error| error.to_string())?;
    *root = path;
    *pending = None;
    Ok(())
}

fn write_notes_root(file: &Path, root: &Path) -> std::io::Result<()> {
    write_app_json(file, root)
}

fn stored_notes_root(file: &Path) -> Option<PathBuf> {
    let root: PathBuf = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
    root.is_absolute().then_some(root)
}

#[derive(Serialize)]
pub(super) struct NoteSummary {
    path: String,
    title: String,
    excerpt: String,
}

#[derive(Serialize)]
pub(super) struct Library {
    folders: Vec<String>,
    notes: Vec<NoteSummary>,
}

fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
}

fn reserved_folder(name: &std::ffi::OsStr) -> bool {
    name.eq_ignore_ascii_case(".git")
        || name.eq_ignore_ascii_case(".assets")
        || name.eq_ignore_ascii_case(".trash")
}

fn library_relative(path: &Path) -> bool {
    path.components().all(|part| {
        matches!(part, Component::Normal(name) if !reserved_folder(name)
        && !(cfg!(windows) && name.as_encoded_bytes().contains(&b':')))
    })
}

fn inside_library(root: &Path, path: &Path) -> bool {
    path.strip_prefix(root).is_ok_and(library_relative)
}

fn safe_note_path(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let relative_path = Path::new(relative);
    if !library_relative(relative_path) || !is_markdown(relative_path) {
        return Err("Недопустимый путь заметки".into());
    }
    Ok(root.join(relative_path))
}

fn checked_existing_note(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let root = root.canonicalize().map_err(|error| error.to_string())?;
    let path = safe_note_path(&root, relative)?
        .canonicalize()
        .map_err(|error| error.to_string())?;
    if !inside_library(&root, &path) || !is_markdown(&path) || !path.is_file() {
        return Err("Путь заметки выходит за пределы библиотеки".into());
    }
    Ok(path)
}

fn notes_root(state: &State<'_, AppState>) -> Result<PathBuf, String> {
    state
        .notes_root
        .lock()
        .map(|value| value.clone())
        .map_err(|_| "Хранилище недоступно".into())
}

fn valid_entry_name(title: &str) -> Result<&str, String> {
    let title = title.trim();
    let reserved = title
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if title.is_empty()
        || title.chars().count() > 80
        || title.ends_with('.')
        || title
            .chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
        || matches!(reserved.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| {
            reserved.strip_prefix(prefix).is_some_and(|suffix| {
                matches!(
                    suffix,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        })
    {
        return Err("Введите допустимое имя до 80 символов".into());
    }
    Ok(title)
}

fn checked_folder(root: &Path, folder: &str) -> Result<PathBuf, String> {
    if !folder.is_empty()
        && (!library_relative(Path::new(folder))
            || cfg!(windows) && folder.contains('\\')
            || folder
                .split('/')
                .any(|part| part.is_empty() || part == "." || part == ".."))
    {
        return Err("Недопустимый путь папки".into());
    }
    let root = root.canonicalize().map_err(|error| error.to_string())?;
    let directory = root
        .join(folder)
        .canonicalize()
        .map_err(|error| error.to_string())?;
    if !inside_library(&root, &directory) || !directory.is_dir() {
        return Err("Папка недоступна в библиотеке заметок".into());
    }
    Ok(directory)
}

fn library_path(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.into()
    } else {
        format!("{folder}/{name}")
    }
}

#[tauri::command]
pub(super) fn create_folder(
    title: String,
    folder: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let title = valid_entry_name(&title)?;
    if title.eq_ignore_ascii_case(".trash") {
        return Err("Имя .trash зарезервировано для корзины".into());
    }
    if title.eq_ignore_ascii_case(".assets") {
        return Err("Папка .assets предназначена для вложений".into());
    }
    if title.eq_ignore_ascii_case(".git") {
        return Err("Имя .git зарезервировано для служебной папки Git".into());
    }
    let directory = checked_folder(&notes_root(&state)?, &folder)?;
    fs::create_dir(directory.join(title)).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            "Папка с таким именем уже существует".into()
        } else {
            error.to_string()
        }
    })?;
    Ok(library_path(&folder, title))
}

#[tauri::command]
pub(super) fn move_folder(
    path: String,
    parent: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let root = notes_root(&state)?;
    if path.is_empty() {
        return Err("Корневую папку переместить нельзя".into());
    }
    let source = checked_folder(&root, &path)?;
    let destination_parent = checked_folder(&root, &parent)?;
    let canonical_root = checked_folder(&root, "")?;
    if source != canonical_root.join(&path) || destination_parent != canonical_root.join(&parent) {
        return Err("Нельзя перемещать папки через символические ссылки".into());
    }
    if destination_parent.starts_with(&source) {
        return Err("Нельзя перенести папку внутрь самой себя".into());
    }
    let name = path.rsplit('/').next().unwrap_or_default();
    let destination = destination_parent.join(name);
    if destination != source {
        match fs::symlink_metadata(&destination) {
            Ok(_) => return Err("Папка с таким именем уже существует".into()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.to_string()),
        }
        fs::rename(&source, &destination).map_err(|error| error.to_string())?;
    }
    Ok(library_path(&parent, name))
}

fn absent(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err("Запись с таким именем уже существует".into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

fn local_folder(root: &Path, path: &str) -> Result<PathBuf, String> {
    if path.is_empty() {
        return Err("Корневую папку изменить нельзя".into());
    }
    let source = checked_folder(root, path)?;
    if source != checked_folder(root, "")?.join(path) {
        return Err("Нельзя изменять папки через ссылки".into());
    }
    Ok(source)
}

fn rename_folder_at(root: &Path, path: &str, title: &str) -> Result<String, String> {
    let source = local_folder(root, path)?;
    let title = valid_entry_name(title)?;
    if reserved_folder(title.as_ref()) {
        return Err("Это имя зарезервировано".into());
    }
    let destination = source.with_file_name(title);
    if destination != source {
        absent(&destination)?;
        fs::rename(&source, &destination).map_err(|error| error.to_string())?;
    }
    Ok(library_path(
        path.rsplit_once('/').map_or("", |(parent, _)| parent),
        title,
    ))
}

fn trash_folder_at(root: &Path, path: &str) -> Result<(), String> {
    let source = local_folder(root, path)?;
    let trash = checked_folder(root, "")?.join(".trash");
    if let Err(error) = fs::create_dir(&trash) {
        if error.kind() != io::ErrorKind::AlreadyExists {
            return Err(error.to_string());
        }
    }
    if !fs::symlink_metadata(&trash)
        .map_err(|error| error.to_string())?
        .file_type()
        .is_dir()
        || trash.canonicalize().map_err(|error| error.to_string())? != trash
    {
        return Err("Корзина заметок недоступна".into());
    }
    let entry = tempfile::Builder::new()
        .prefix("folder-")
        .tempdir_in(trash)
        .map_err(|error| error.to_string())?;
    let destination = entry
        .path()
        .join(source.file_name().ok_or("Недопустимый путь папки")?);
    fs::rename(source, destination).map_err(|error| error.to_string())?;
    let _ = entry.keep();
    Ok(())
}

fn rename_note_at(root: &Path, path: &str, title: &str) -> Result<(NoteSummary, String), String> {
    let title = valid_entry_name(title)?;
    let root = checked_folder(root, "")?;
    let source = checked_existing_note(&root, path)?;
    if source != safe_note_path(&root, path)? {
        return Err("Нельзя изменять заметки через ссылки".into());
    }
    if fs::metadata(&source)
        .map_err(|error| error.to_string())?
        .len()
        > 16 * 1024 * 1024
    {
        return Err("Заметка превышает ограничение 16 МБ".into());
    }
    let filename = format!("{title}.md");
    let destination = source.with_file_name(&filename);
    let mut content = fs::read_to_string(&source).map_err(|error| error.to_string())?;
    let mut start = 0;
    for line in content.split_inclusive('\n') {
        if line.starts_with("# ") {
            let end = start + line.trim_end_matches(['\r', '\n']).len();
            content.replace_range(start + 2..end, title);
            break;
        }
        start += line.len();
    }
    let (_, excerpt) = read_preview(&source).unwrap_or_default();
    let mut temporary =
        tempfile::NamedTempFile::new_in(source.parent().ok_or("Недопустимый путь")?)
            .map_err(|error| error.to_string())?;
    temporary
        .write_all(content.as_bytes())
        .map_err(|error| error.to_string())?;
    if destination == source {
        temporary
            .persist(&destination)
            .map_err(|error| error.to_string())?;
    } else {
        absent(&destination)?;
        temporary
            .persist_noclobber(&destination)
            .map_err(|error| error.to_string())?;
        if let Err(error) = fs::remove_file(&source) {
            let _ = fs::remove_file(&destination);
            return Err(error.to_string());
        }
    }
    let parent = path.rsplit_once('/').map_or("", |(parent, _)| parent);
    Ok((
        NoteSummary {
            path: library_path(parent, &filename),
            title: title.into(),
            excerpt,
        },
        content,
    ))
}

#[tauri::command]
pub(super) fn rename_note(
    path: String,
    title: String,
    state: State<'_, AppState>,
) -> Result<(NoteSummary, String), String> {
    rename_note_at(&notes_root(&state)?, &path, &title)
}
#[tauri::command]
pub(super) fn rename_folder(
    path: String,
    title: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    rename_folder_at(&notes_root(&state)?, &path, &title)
}
#[tauri::command]
pub(super) fn trash_folder(path: String, state: State<'_, AppState>) -> Result<(), String> {
    trash_folder_at(&notes_root(&state)?, &path)
}

#[tauri::command]
pub(super) fn create_note(
    title: String,
    folder: String,
    state: State<'_, AppState>,
) -> Result<NoteSummary, String> {
    let title = valid_entry_name(&title)?;
    let directory = checked_folder(&notes_root(&state)?, &folder)?;
    let filename = format!("{title}.md");
    let content = format!("# {title}\n");
    let mut temporary =
        tempfile::NamedTempFile::new_in(&directory).map_err(|error| error.to_string())?;
    temporary
        .write_all(content.as_bytes())
        .map_err(|error| error.to_string())?;
    temporary
        .persist_noclobber(directory.join(&filename))
        .map_err(|error| {
            if error.error.kind() == std::io::ErrorKind::AlreadyExists {
                "Заметка с таким именем уже существует".into()
            } else {
                error.error.to_string()
            }
        })?;
    Ok(NoteSummary {
        path: library_path(&folder, &filename),
        title: title.into(),
        excerpt: String::new(),
    })
}

#[tauri::command]
pub(super) async fn list_library(state: State<'_, AppState>) -> Result<Library, String> {
    let root = notes_root(&state)?;
    tauri::async_runtime::spawn_blocking(move || scan_library(&root))
        .await
        .map_err(|error| error.to_string())?
}

fn read_preview(path: &Path) -> io::Result<(Option<String>, String)> {
    let mut title = None;
    let mut excerpt = String::new();
    let mut remaining = 120;
    for line in BufReader::new(fs::File::open(path)?).lines() {
        let line = line?;
        if title.is_none() {
            title = line.strip_prefix("# ").map(str::to_owned);
        }
        if remaining > 0 && !line.trim_start().starts_with('#') {
            for word in line.split_whitespace() {
                if !excerpt.is_empty() {
                    excerpt.push(' ');
                    remaining -= 1;
                }
                for ch in word.chars().take(remaining) {
                    excerpt.push(ch);
                    remaining -= 1;
                }
                if remaining == 0 {
                    break;
                }
            }
        }
        if title.is_some() && remaining == 0 {
            break;
        }
    }
    Ok((title, excerpt))
}

fn scan_library(root: &Path) -> Result<Library, String> {
    fs::create_dir_all(root).map_err(|error| error.to_string())?;
    let mut notes = Vec::new();
    let mut folders = Vec::new();
    for entry in WalkDir::new(root)
        .follow_links(false)
        .min_depth(1)
        .into_iter()
        .filter_entry(|entry| !entry.file_type().is_dir() || !reserved_folder(entry.file_name()))
        .filter_map(Result::ok)
    {
        let path = entry.path();
        if !entry.file_type().is_dir() && (!entry.file_type().is_file() || !is_markdown(path)) {
            continue;
        }
        let Some(relative) = path
            .strip_prefix(root)
            .map_err(|error| error.to_string())?
            .to_str()
        else {
            continue;
        };
        let relative = if cfg!(windows) {
            relative.replace('\\', "/")
        } else {
            relative.to_owned()
        };
        if entry.file_type().is_dir() {
            folders.push(relative);
            continue;
        }
        // Keep an unreadable note discoverable. Opening it reports the underlying I/O error.
        let (heading, excerpt) = read_preview(path).unwrap_or_default();
        let title = heading
            .or_else(|| {
                path.file_stem()
                    .and_then(|value| value.to_str())
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| "Без названия".into());
        let modified = fs::metadata(path)
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|value| value.duration_since(UNIX_EPOCH).ok())
            .map(|value| value.as_secs())
            .unwrap_or(0);
        notes.push((
            modified,
            NoteSummary {
                path: relative,
                title,
                excerpt,
            },
        ));
    }
    notes.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    Ok(Library {
        folders,
        notes: notes.into_iter().map(|(_, note)| note).collect(),
    })
}

#[tauri::command]
pub(super) fn read_note(path: String, state: State<'_, AppState>) -> Result<String, String> {
    let root = notes_root(&state)?;
    fs::read_to_string(checked_existing_note(&root, &path)?).map_err(|error| error.to_string())
}

#[tauri::command]
pub(super) fn delete_note(path: String, state: State<'_, AppState>) -> Result<(), String> {
    delete_note_file(&notes_root(&state)?, &path)
}

fn delete_note_file(root: &Path, relative: &str) -> Result<(), String> {
    let path = safe_note_path(root, relative)?;
    checked_existing_note(root, relative)?;
    if !fs::symlink_metadata(&path)
        .map_err(|error| error.to_string())?
        .is_file()
    {
        return Err("Путь не указывает на файл заметки".into());
    }
    fs::remove_file(path).map_err(|error| error.to_string())
}

#[tauri::command]
pub(super) fn save_note(
    path: String,
    content: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    if content.len() > 16 * 1024 * 1024 {
        return Err("Заметка превышает ограничение 16 МБ".into());
    }
    let root = notes_root(&state)?;
    let destination = safe_note_path(&root, &path)?;
    if let Some(parent) = destination.parent() {
        let canonical_root = root.canonicalize().map_err(|error| error.to_string())?;
        let mut existing = parent;
        while !existing.exists() {
            existing = existing.parent().ok_or("Недопустимый путь заметки")?;
        }
        let canonical_existing = existing.canonicalize().map_err(|error| error.to_string())?;
        if !inside_library(&canonical_root, &canonical_existing) {
            return Err("Путь заметки выходит за пределы библиотеки".into());
        }
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        let canonical_parent = parent.canonicalize().map_err(|error| error.to_string())?;
        if !inside_library(&canonical_root, &canonical_parent) {
            return Err("Путь заметки выходит за пределы библиотеки".into());
        }
    }
    let parent = destination.parent().ok_or("Недопустимый путь заметки")?;
    let mut temporary =
        tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
    temporary
        .write_all(content.as_bytes())
        .map_err(|error| error.to_string())?;
    temporary
        .as_file()
        .sync_all()
        .map_err(|error| error.to_string())?;
    temporary
        .persist(destination)
        .map_err(|error| error.error.to_string())?;
    Ok(())
}

fn default_library(documents: &Path) -> io::Result<PathBuf> {
    // Older installations can use the default directory without a saved preference.
    let previous = documents.join("My Simple AI").join("notes");
    if previous.try_exists()? {
        return Ok(previous);
    }
    Ok(documents.join("Simple Harness").join("notes"))
}

pub(super) fn initialize(app: &tauri::AppHandle) -> tauri::Result<AppState> {
    let root = if let Some(saved) = stored_notes_root(&notes_settings_file(app)?) {
        saved
    } else if app.config().identifier == "ai.mysimple.desktop.notebook-preview" {
        let preview = app.path().app_data_dir()?.join("preview-notes");
        fs::create_dir_all(&preview)?;
        preview
    } else {
        let documents = app
            .path()
            .document_dir()
            .or_else(|_| app.path().home_dir().map(|home| home.join("Documents")))?;
        let default = default_library(&documents)?;
        fs::create_dir_all(&default)?;
        default
    };
    Ok(AppState {
        notes_root: Mutex::new(root),
        pending_notes_root: Mutex::new(None),
    })
}

#[cfg(test)]
mod tests {
    use super::{
        checked_folder, delete_note_file, safe_note_path, scan_library, stored_notes_root,
        write_notes_root,
    };
    use std::path::Path;

    #[test]
    fn default_library_prefers_an_existing_my_simple_ai_folder_without_moving_notes() {
        let documents = tempfile::tempdir().unwrap();
        let new = documents.path().join("Simple Harness/notes");
        assert_eq!(super::default_library(documents.path()).unwrap(), new);
        let old = documents.path().join("My Simple AI/notes");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("saved.md"), "still here").unwrap();
        assert_eq!(super::default_library(documents.path()).unwrap(), old);
        assert!(!new.exists());
        assert_eq!(
            std::fs::read_to_string(old.join("saved.md")).unwrap(),
            "still here"
        );
    }

    #[test]
    fn deletes_only_the_selected_markdown_file_in_the_library() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("notes");
        std::fs::create_dir_all(root.join("project")).unwrap();
        let selected = root.join("project/selected.md");
        let remaining = root.join("project/remaining.md");
        let outside = temporary.path().join("outside.md");
        for path in [&selected, &remaining, &outside] {
            std::fs::write(path, "# Note").unwrap();
        }
        assert!(delete_note_file(&root, "../outside.md").is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&remaining, root.join("alias.md")).unwrap();
            assert!(delete_note_file(&root, "alias.md").is_err());
        }
        delete_note_file(&root, "project/selected.md").unwrap();
        assert!(!selected.exists());
        assert!(remaining.is_file());
        assert!(outside.is_file());
    }

    #[test]
    fn library_omits_git_metadata_and_keeps_other_hidden_note_folders() {
        let library = tempfile::tempdir().unwrap();
        let root = library.path();
        for path in [
            ".git/internal.md",
            "Project/.git/internal.md",
            ".drafts/note.md",
        ] {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "# Note").unwrap();
        }

        let library = scan_library(root).unwrap();
        assert!(library.folders.contains(&".drafts".into()));
        assert!(library.folders.contains(&"Project".into()));
        assert_eq!(library.folders.len(), 2);
        assert_eq!(library.notes.len(), 1);
        assert_eq!(library.notes[0].path, ".drafts/note.md");
    }

    #[test]
    fn invalid_utf8_in_one_note_does_not_hide_the_library() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(directory.path().join("broken.md"), [0xff]).unwrap();
        std::fs::write(
            directory.path().join("good.md"),
            "# Heading\n Hello   world",
        )
        .unwrap();
        let library = scan_library(directory.path()).unwrap();
        let good = library
            .notes
            .iter()
            .find(|note| note.path == "good.md")
            .unwrap();
        assert_eq!(good.title, "Heading");
        assert_eq!(good.excerpt, "Hello world");
        let broken = library
            .notes
            .iter()
            .find(|note| note.path == "broken.md")
            .unwrap();
        assert_eq!(broken.title, "broken");
        assert!(broken.excerpt.is_empty());
    }

    #[test]
    fn preview_finds_a_late_heading_and_limits_unicode_by_character() {
        let directory = tempfile::tempdir().unwrap();
        let note = directory.path().join("draft.md");
        let paragraph = "я".repeat(116);
        std::fs::write(
            &note,
            format!("## Subtitle\n  Всё\t{paragraph} лишнее\n# Title\n"),
        )
        .unwrap();
        let (heading, excerpt) = super::read_preview(&note).unwrap();
        assert_eq!(heading.as_deref(), Some("Title"));
        assert_eq!(excerpt, format!("Всё {paragraph}"));
    }

    #[test]
    fn reserved_library_directories_are_excluded_from_direct_access() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        for folder in ["nested/.git", ".assets"] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
            assert!(checked_folder(root, folder).is_err());
            assert!(safe_note_path(root, &format!("{folder}/note.md")).is_err());
        }
        assert!(safe_note_path(root, ".drafts/note.md").is_ok());
    }

    #[test]
    fn saves_and_replaces_the_configured_note_folder() {
        let temporary = tempfile::tempdir().unwrap();
        let file = temporary.path().join("settings").join("notes-root.json");
        assert_eq!(stored_notes_root(&file), None);
        let first = temporary.path().join("Первая папка");
        let second = temporary.path().join("Вторая папка");
        for root in [&first, &second] {
            write_notes_root(&file, root).unwrap();
            assert_eq!(stored_notes_root(&file).as_ref(), Some(root));
        }
    }

    #[test]
    fn note_paths_are_relative_markdown_files() {
        let root = Path::new("notes");
        assert!(safe_note_path(root, "folder/note.md").is_ok());
        assert!(safe_note_path(root, "folder/note.MD").is_ok());
        assert!(safe_note_path(root, "../secret.md").is_err());
        assert!(safe_note_path(root, "/absolute.md").is_err());
        assert!(safe_note_path(root, "script.py").is_err());
    }

    #[test]
    fn folder_paths_resolve_existing_directories_inside_the_library() {
        let library = tempfile::tempdir().unwrap();
        let root = library.path().join("notes");
        std::fs::create_dir_all(root.join("Идеи/Проекты")).unwrap();
        assert_eq!(
            checked_folder(&root, "").unwrap(),
            root.canonicalize().unwrap()
        );
        assert!(checked_folder(&root, "Идеи/Проекты").is_ok());
        for folder in ["../", "/tmp", "Идеи/../", "Идеи\\Проекты", "Нет папки"]
        {
            assert!(checked_folder(&root, folder).is_err(), "{folder}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(library.path(), root.join("outside")).unwrap();
            assert!(checked_folder(&root, "outside").is_err());
        }
    }

    #[test]
    fn notebook_names_preserve_contents_without_overwriting() {
        use super::{rename_folder_at, rename_note_at, trash_folder_at};
        use std::fs;

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("Old/Child")).unwrap();
        fs::write(root.join("Old/Child/Before.md"), "# Before\r\n\r\nBody\r\n").unwrap();
        fs::write(root.join("Old/Child/Existing.md"), "Protected").unwrap();
        assert!(rename_note_at(root, "Old/Child/Before.md", "Existing").is_err());
        assert_eq!(
            fs::read_to_string(root.join("Old/Child/Existing.md")).unwrap(),
            "Protected"
        );
        let (note, content) = rename_note_at(root, "Old/Child/Before.md", "After").unwrap();
        assert_eq!(note.path, "Old/Child/After.md");
        assert_eq!(content, "# After\r\n\r\nBody\r\n");
        assert!(!root.join("Old/Child/Before.md").exists());
        assert!(rename_folder_at(root, "Old", ".trash").is_err());
        assert!(trash_folder_at(root, "").is_err());
        assert_eq!(rename_folder_at(root, "Old", "New").unwrap(), "New");
        trash_folder_at(root, "New").unwrap();
        assert!(scan_library(root).unwrap().notes.is_empty());
        let entry = fs::read_dir(root.join(".trash"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(
            fs::read_to_string(entry.join("New/Child/After.md")).unwrap(),
            content
        );
    }
}
