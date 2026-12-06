use crate::release_plugins::{enabled_package, Package};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader, Read, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{mpsc, Arc, Mutex},
    time::Duration,
};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;

const ERROR: &str =
    "Исполнитель плагина завершился. Откройте плагин снова и проверьте зависимости.";
const BOOT: &str = "import sys,runpy; sys.path.insert(0,sys.argv.pop(1)); runpy.run_module('worker',run_name='__main__')";
type Result<T> = std::result::Result<T, String>;
type Slot = Arc<Mutex<Option<Worker>>>;

#[derive(Default)]
pub struct Workers(Mutex<BTreeMap<String, Slot>>);

struct Worker {
    session: String,
    child: Child,
    input: Option<ChildStdin>,
    replies: mpsc::Receiver<Vec<u8>>,
    _scripts: tempfile::TempDir,
}

impl Worker {
    fn launch(app: &AppHandle, id: &str, session: String, package: Package) -> Result<Self> {
        let scripts = tempfile::tempdir().map_err(|e| e.to_string())?;
        for (name, source) in package.files {
            fs::write(scripts.path().join(name), source).map_err(|e| e.to_string())?;
        }
        let root = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
        let data = root.join("plugins").join("workspaces").join(id);
        fs::create_dir_all(&data).map_err(|e| e.to_string())?;
        let mut command = Command::new(crate::release_actions::python()?);
        command
            .args(["-I", "-u", "-X", "utf8", "-c", BOOT])
            .arg(scripts.path())
            .arg(data)
            .current_dir(scripts.path())
            .env_remove("PYTHONPATH")
            .env_remove("PYTEST_ADDOPTS")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let mut child = command.spawn().map_err(|e| e.to_string())?;
        let input = child.stdin.take();
        let output = child.stdout.take().ok_or(ERROR)?;
        let (sender, replies) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let mut reader = BufReader::new(output);
            loop {
                let mut line = Vec::new();
                if reader
                    .by_ref()
                    .take(36 * 1024 * 1024)
                    .read_until(b'\n', &mut line)
                    .is_err()
                    || line.last() != Some(&b'\n')
                    || sender.send(line).is_err()
                {
                    break;
                }
            }
        });
        Ok(Self {
            session,
            child,
            input,
            replies,
            _scripts: scripts,
        })
    }

    fn call(&mut self, action: &str, data: Value) -> Result<Value> {
        let input = self.input.as_mut().ok_or(ERROR)?;
        writeln!(input, "{}", json!({"action": action, "data": data})).map_err(|_| ERROR)?;
        let bytes = self
            .replies
            .recv_timeout(Duration::from_secs(270))
            .map_err(|_| ERROR)?;
        serde_json::from_slice(&bytes).map_err(|_| ERROR.into())
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.input.take();
        for _ in 0..30 {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn stop(app: &AppHandle, id: &str) {
    let state = app.state::<Workers>();
    if let Ok(mut slots) = state.0.lock() {
        if let Some(slot) = slots.remove(id) {
            std::thread::spawn(move || drop(slot));
        }
    };
}

#[tauri::command]
pub async fn release_worker_close(app: AppHandle, id: String, session: String) {
    let _ = tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Workers>();
        let slot = state
            .0
            .lock()
            .ok()
            .and_then(|slots| slots.get(&id).cloned());
        if let Some(slot) = slot {
            if let Ok(mut worker) = slot.lock() {
                if worker.as_ref().is_some_and(|w| w.session == session) {
                    worker.take();
                }
            }
        }
    })
    .await;
}

#[tauri::command]
pub async fn release_worker_call(
    app: AppHandle,
    id: String,
    session: String,
    action: String,
    data: Value,
) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::release_plugins::validate_id(&id)?;
        if session.is_empty() || session.len() > 64 || action.len() > 80 || !data.is_object() {
            return Err("Проверьте параметры команды плагина.".into());
        }
        if action == "pick-file" {
            let allowed = |pkg: Package| {
                pkg.sidebar.is_some_and(|ui| {
                    ui.worker.is_some() && ui.uses.iter().any(|name| name == "pick-file")
                })
            };
            if !allowed(enabled_package(&app, &id)?) {
                return Err("Плагин не запросил выбор файла.".into());
            }
            let title = data["title"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control));
            let extension = data["extension"].as_str().filter(|s| {
                (1..=12).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric())
            });
            let (Some(title), Some(ext)) = (title, extension) else {
                return Err("Проверьте название окна и расширение файла.".into());
            };
            let selected = app
                .dialog()
                .file()
                .set_title(title)
                .add_filter(ext, &[ext])
                .blocking_pick_file();
            if !allowed(enabled_package(&app, &id)?) {
                return Err("Доступ к выбору файла отключён.".into());
            }
            return match selected {
                Some(file) => file
                    .into_path()
                    .map(|p| json!(p))
                    .map_err(|_| "Выберите локальный файл.".into()),
                None => Ok(Value::Null),
            };
        }
        let state = app.state::<Workers>();
        let slot = {
            let mut slots = state.0.lock().map_err(|_| ERROR)?;
            slots.entry(id.clone()).or_default().clone()
        };
        let mut worker = slot.lock().map_err(|_| ERROR)?;
        // A call may have waited behind a long-running task during an update or disconnect.
        if !state
            .0
            .lock()
            .map_err(|_| ERROR)?
            .get(&id)
            .is_some_and(|current| Arc::ptr_eq(&slot, current))
        {
            return Err("Состояние плагина изменилось. Откройте его снова.".into());
        }
        if worker.as_ref().is_none_or(|w| w.session != session) {
            let package = enabled_package(&app, &id)?;
            if package.sidebar.as_ref().and_then(|ui| ui.worker.as_deref()) != Some("worker.py") {
                return Err("Плагин не объявил локальный исполнитель.".into());
            }
            *worker = Some(Worker::launch(&app, &id, session, package)?);
        }
        let reply = match worker.as_mut().ok_or(ERROR)?.call(&action, data) {
            Ok(reply) => reply,
            Err(reason) => {
                worker.take();
                return Err(reason);
            }
        };
        if let Some(error) = reply.get("error").and_then(Value::as_str) {
            return Err(error.to_owned());
        }
        Ok(reply["value"].clone())
    })
    .await
    .map_err(|_| ERROR.to_string())?
}
