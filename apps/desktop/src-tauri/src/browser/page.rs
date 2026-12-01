use super::{allowed_url, child_tab};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager, Url, Webview};
use tokio::{sync::oneshot, time};
use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
use windows_core::{HSTRING, PCWSTR};

const SCRIPT: &str = include_str!("page.js");
const PAGE_CHANGED: &str = "Страница изменилась или ещё загружается. Повторите запрос.";
const NO_PAGE: &str = "Откройте страницу в панели браузера.";
const CALL_TIMEOUT: Duration = Duration::from_millis(1700);

#[derive(Debug, Deserialize, PartialEq, Serialize)]
pub struct Snapshot {
    url: String,
    title: String,
    text: String,
    elements: Vec<Value>,
}

#[derive(Deserialize)]
struct Evaluation {
    snapshot: Option<Snapshot>,
    count: Option<usize>,
    #[serde(default)]
    names: Vec<String>,
    before_url: Option<String>,
    error: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Role {
    Button,
    Link,
    Control,
    Field,
    Select,
    Text,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    role: Role,
    label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    locator: Option<Locator>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Locator {
    by: Attribute,
    value: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Attribute {
    HtmlId,
    TestId,
    Name,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum BrowserStep {
    Find { target: Target },
    Highlight { target: Target },
    Click { target: Target },
    Fill { target: Target, value: String },
    Select { target: Target, value: String },
    Scroll { direction: Direction },
    Read,
    Clear,
}

impl BrowserStep {
    fn kind(&self) -> &'static str {
        match self {
            Self::Find { .. } => "find",
            Self::Highlight { .. } => "highlight",
            Self::Click { .. } => "click",
            Self::Fill { .. } => "fill",
            Self::Select { .. } => "select",
            Self::Scroll { .. } => "scroll",
            Self::Read => "read",
            Self::Clear => "clear",
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Direction {
    Up,
    Down,
    Top,
    Bottom,
}

#[derive(Serialize)]
pub struct StepResult {
    count: usize,
    names: Vec<String>,
    state: Option<Snapshot>,
}

#[tauri::command]
pub async fn browser_step(
    app: AppHandle,
    tab_id: String,
    action: BrowserStep,
) -> Result<StepResult, String> {
    let settings = super::settings::load_browser_settings(app.clone())?;
    if !settings.permits(action.kind()) {
        return Err("Команда выключена в настройках «Чат и браузер».".into());
    }
    let include_text = settings.permits("read");
    let child = child_tab(&app, &tab_id)?;
    let target = match &action {
        BrowserStep::Find { target }
        | BrowserStep::Highlight { target }
        | BrowserStep::Click { target }
        | BrowserStep::Fill { target, .. }
        | BrowserStep::Select { target, .. } => Some(target),
        _ => None,
    };
    if target
        .and_then(|target| target.label.as_deref())
        .is_some_and(|label| label.trim().is_empty() || label.chars().count() > 240)
    {
        return Err("Нужна понятная подпись элемента длиной до 240 символов.".into());
    }
    if target
        .and_then(|target| target.id.as_deref())
        .is_some_and(|id| {
            id.is_empty() || id.len() > 32 || !id.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
    {
        return Err("Недопустимый идентификатор элемента.".into());
    }
    if let Some(target) = target {
        if target.locator.as_ref().is_some_and(|locator| {
            !matches!(action, BrowserStep::Find { .. })
                || target.id.is_some()
                || target.label.is_some()
                || locator.value.trim().is_empty()
                || locator.value.chars().count() > 240
        }) {
            return Err("Уточните атрибут и значение локатора.".into());
        }
    }
    if matches!(&action, BrowserStep::Fill { value, .. } | BrowserStep::Select { value, .. } if value.chars().count() > 2000)
    {
        return Err("Значение поля слишком длинное.".into());
    }
    if matches!(action, BrowserStep::Read) {
        return Ok(StepResult {
            count: 1,
            names: Vec::new(),
            state: Some(read_page(&child, include_text).await?),
        });
    }
    let mutating = !matches!(action, BrowserStep::Find { .. });
    let result = evaluate_page(
        &child,
        json!({ "ui": action, "includeText": include_text }),
        mutating,
    )
    .await?;
    if let Some(error) = result.error {
        return Err(error);
    }
    let count = result.count.ok_or(PAGE_CHANGED)?;
    let mut state = result.snapshot;
    if mutating {
        if count > 0 {
            time::sleep(Duration::from_millis(280)).await;
        }
        state = read_page(&child, include_text).await.ok();
        if state.is_none()
            || (matches!(action, BrowserStep::Click { .. })
                && result
                    .before_url
                    .as_ref()
                    .is_some_and(|before| state.as_ref().is_some_and(|page| page.url == *before)))
        {
            time::sleep(Duration::from_millis(450)).await;
            state = read_page(&child, include_text).await.ok().or(state);
        }
    }
    Ok(StepResult {
        count,
        names: result.names,
        state,
    })
}

async fn read_page(child: &Webview, include_text: bool) -> Result<Snapshot, String> {
    let result = evaluate_page(child, json!({ "includeText": include_text }), false).await?;
    result
        .snapshot
        .ok_or_else(|| result.error.unwrap_or_else(|| PAGE_CHANGED.into()))
}

async fn evaluate_page(
    child: &Webview,
    mut request: Value,
    mutating: bool,
) -> Result<Evaluation, String> {
    let frame_tree = devtools_call(child, "Page.getFrameTree", json!({})).await?;
    let frame = &frame_tree["frameTree"]["frame"];
    let frame_id = frame["id"].as_str().ok_or(PAGE_CHANGED)?;
    let base_url = frame["url"].as_str().ok_or(NO_PAGE)?;
    let url = format!("{base_url}{}", frame["urlFragment"].as_str().unwrap_or(""));
    let parsed_url = Url::parse(&url).map_err(|_| NO_PAGE)?;
    if !allowed_url(
        &parsed_url,
        child.app_handle().config().build.dev_url.as_ref(),
    ) {
        return Err(NO_PAGE.into());
    }
    let world = devtools_call(
        child,
        "Page.createIsolatedWorld",
        json!({ "frameId": frame_id, "worldName": "my-simple-ai-page" }),
    )
    .await?;
    let context_id = world["executionContextId"].as_u64().ok_or(PAGE_CHANGED)?;
    if mutating {
        let current = devtools_call(child, "Page.getFrameTree", json!({})).await?;
        let current_frame = &current["frameTree"]["frame"];
        if frame["loaderId"].as_str().is_none()
            || current_frame["loaderId"] != frame["loaderId"]
            || current_frame["id"] != frame["id"]
        {
            return Err(PAGE_CHANGED.into());
        }
    }
    // No text from the user or page is interpolated as executable code.
    request["url"] = json!(url);
    if mutating {
        let expires_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "Не удалось сверить время команды.")?
            + Duration::from_millis(1200);
        request["expiresAt"] = json!(expires_at.as_millis() as u64);
    }
    let evaluation = devtools_call(
        child,
        "Runtime.evaluate",
        json!({
            "contextId": context_id,
            "expression": format!("({SCRIPT})({request})"),
            "returnByValue": true,
        }),
    )
    .await
    .map_err(|error| {
        if mutating {
            format!("Не удалось подтвердить результат действия. Проверьте страницу. {error}")
        } else {
            error
        }
    })?;
    serde_json::from_value(evaluation["result"]["value"].clone()).map_err(|_| PAGE_CHANGED.into())
}

pub(super) async fn devtools_call(
    child: &Webview,
    method: &'static str,
    arguments: Value,
) -> Result<Value, String> {
    let (send, receive) = oneshot::channel();
    child
        .with_webview(move |platform| {
            let method = HSTRING::from(method);
            let arguments = HSTRING::from(arguments.to_string());
            let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                move |status, value| {
                    let _ = send.send(status.map(|()| value).map_err(|_| PAGE_CHANGED.to_string()));
                    Ok(())
                },
            ));
            // WebView2 copies the command arguments during the call and retains the callback.
            unsafe {
                if let Ok(engine) = platform.controller().CoreWebView2() {
                    let _ = engine.CallDevToolsProtocolMethod(
                        PCWSTR(method.as_ptr()),
                        PCWSTR(arguments.as_ptr()),
                        &handler,
                    );
                }
            }
        })
        .map_err(|_| PAGE_CHANGED)?;
    let result = time::timeout(CALL_TIMEOUT, receive)
        .await
        .map_err(|_| PAGE_CHANGED)?
        .map_err(|_| PAGE_CHANGED)??;
    serde_json::from_str(&result).map_err(|_| PAGE_CHANGED.into())
}
