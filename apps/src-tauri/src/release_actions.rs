use crate::models_host::{request_with_messages, ChatMessage, ModelAction, ModelReply};
use crate::release_plugins::{enabled_package, Package, QA_FILES};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};
use tauri::AppHandle;
use tauri_plugin_dialog::DialogExt;

#[tauri::command]
pub async fn release_model_request(
    app: AppHandle,
    provider: Option<String>,
    consumer: Option<String>,
    action: ModelAction,
    server: String,
    model: Option<String>,
    messages: Option<Vec<ChatMessage>>,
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
    request_with_messages(action, &server, model.as_deref(), messages.as_deref()).await
}

const PYTHON_GUIDE: &str = "Установите Python и создайте окружение командами PowerShell: py -m venv \"$env:LOCALAPPDATA/MySimpleAI/qa-venv\" и & \"$env:LOCALAPPDATA/MySimpleAI/qa-venv/Scripts/python.exe\" -m pip install -r https://raw.githubusercontent.com/Pauelbel/my_simple_ai/refs/tags/plugin-autotests-v1.1.0/plugins/autotests/requirements.txt. Для другого окружения задайте MSA_QA_PYTHON и перезапустите приложение.";
const SCENARIO_GUIDE: &str = "Выберите свой файл test_*.py в папке scenarios проекта. В имени допустимы латинские буквы, цифры и подчёркивания.";
const SCRATCH_ERROR: &str = "Не удалось создать временные файлы автотестов. Проверьте свободное место и доступ к временному каталогу.";
const QA_RUNNER: &str = "import runpy,sys; sys.path.insert(0,sys.argv.pop(1)); runpy.run_module('runner',run_name='__main__')";
static QA_RUN: Mutex<()> = Mutex::new(());

#[derive(Deserialize, Serialize)]
pub struct QaTest {
    name: String,
    status: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QaResult {
    ok: bool,
    tests: Vec<QaTest>,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    results_path: Option<String>,
}

pub(crate) fn python() -> Result<PathBuf, String> {
    let path = std::env::var_os("MSA_QA_PYTHON")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("LOCALAPPDATA").map(|dir| {
                PathBuf::from(dir)
                    .join("MySimpleAI")
                    .join("qa-venv")
                    .join("Scripts")
                    .join("python.exe")
            })
        })
        .ok_or(PYTHON_GUIDE)?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if path.is_absolute()
        && (name.eq_ignore_ascii_case("python.exe") || cfg!(unix) && name == "python")
        && path.is_file()
    {
        Ok(path)
    } else {
        Err(PYTHON_GUIDE.into())
    }
}

fn validate_scenario(path: &Path) -> bool {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    path.is_absolute()
        && path.extension().is_some_and(|s| s == "py")
        && stem.strip_prefix("test_").is_some_and(|name| {
            !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
        && path
            .parent()
            .and_then(|p| p.file_name())
            .is_some_and(|s| s == "scenarios")
        && path.is_file()
}

fn run_qa(package: Package, scenario: Option<PathBuf>) -> Result<QaResult, String> {
    let interpreter = python()?;
    let tmp = tempfile::tempdir().map_err(|_| SCRATCH_ERROR)?;
    for name in QA_FILES {
        let contents = package
            .files
            .get(name)
            .ok_or("Пакет автотестов неполон. Установите его заново.")?;
        fs::write(tmp.path().join(name), contents).map_err(|_| SCRATCH_ERROR)?;
    }
    let mut output = tempfile::tempfile_in(tmp.path()).map_err(|_| SCRATCH_ERROR)?;
    let mut command = Command::new(interpreter);
    command
        .current_dir(tmp.path())
        .args(["-I", "-X", "utf8", "-c", QA_RUNNER])
        .arg(tmp.path())
        .stdin(Stdio::null())
        .stdout(output.try_clone().map_err(|_| SCRATCH_ERROR)?)
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    if let Some(path) = &scenario {
        command.arg("run-selected").arg(path);
    } else {
        command.arg("check-demo");
    }
    let mut child = command.spawn().map_err(|_| PYTHON_GUIDE)?;
    let limit = Duration::from_secs(if scenario.is_some() { 215 } else { 100 });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < limit => thread::sleep(Duration::from_millis(100)),
            _ => {
                #[cfg(windows)]
                if let Some(windows) = std::env::var_os("SystemRoot")
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
                {
                    use std::os::windows::process::CommandExt;
                    let _ = Command::new(windows.join("System32/taskkill.exe"))
                        .args(["/F", "/T", "/PID"])
                        .arg(child.id().to_string())
                        .creation_flags(0x08000000)
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                }
                let _ = child.kill();
                let _ = child.wait();
                return Err("Время выполнения истекло. Проверьте Microsoft Edge и сценарий перед повторным запуском.".into());
            }
        }
    };
    output.rewind().map_err(|_| SCRATCH_ERROR)?;
    let mut bytes = Vec::new();
    output
        .take(256 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| SCRATCH_ERROR)?;
    if bytes.len() > 256 * 1024 {
        return Err(
            "Отчёт запуска слишком большой. Подробности находятся в папке runs проекта.".into(),
        );
    }
    let mut summary: QaResult = serde_json::from_slice(&bytes)
        .map_err(|_| format!("Не удалось прочитать результат проверки. Проверьте, что файл доступен, имеет роль теста и окружение готово. {PYTHON_GUIDE}"))?;
    summary.ok &= status.success();
    if scenario.is_none() {
        summary.message = if summary.ok {
            "Локальный сценарий записан и воспроизведён в Microsoft Edge.".into()
        } else {
            format!("Локальный сценарий завершился ошибкой. Проверьте Microsoft Edge и зависимости. {PYTHON_GUIDE}")
        };
    }
    Ok(summary)
}

async fn select_and_run(app: AppHandle, select: bool) -> Result<Option<QaResult>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = QA_RUN
            .try_lock()
            .map_err(|_| "Уже выполняется проверка автотестов.")?;
        let mut package = enabled_package(&app, "autotests")?;
        let mut scenario = None;
        if select {
            let Some(chosen) = app
                .dialog()
                .file()
                .set_title("Выполнить свой доверенный сценарий test_*.py из папки scenarios")
                .add_filter("Сценарии Python", &["py"])
                .blocking_pick_file()
            else {
                return Ok(None);
            };
            let selected = chosen.into_path().map_err(|_| SCENARIO_GUIDE)?;
            if !validate_scenario(&selected) {
                return Err(SCENARIO_GUIDE.into());
            }
            // Permission may have changed while the native file chooser was open.
            package = enabled_package(&app, "autotests")?;
            scenario = Some(selected);
        }
        run_qa(package, scenario).map(Some)
    })
    .await
    .map_err(|_| "Не удалось завершить запуск автотестов.")?
}

#[tauri::command]
pub async fn release_qa_demo(app: AppHandle) -> Result<QaResult, String> {
    select_and_run(app, false)
        .await?
        .ok_or_else(|| "Проверка отменена.".into())
}

#[tauri::command]
pub async fn release_qa_project(app: AppHandle) -> Result<Option<QaResult>, String> {
    select_and_run(app, true).await
}

#[cfg(test)]
#[path = "../../../tests/native-release-actions.rs"]
mod tests;
