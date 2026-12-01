use serde::{Deserialize, Serialize};
use tauri::webview::{NewWindowResponse, WebviewBuilder};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, Rect, Url, Webview, WebviewUrl};

use windows_sys::Win32::{
    Foundation::POINT,
    Graphics::Gdi::ScreenToClient,
    UI::{
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON},
        WindowsAndMessaging::{GetCursorPos, GetSystemMetrics, SM_SWAPBUTTON},
    },
};

pub mod page;
pub mod settings;

#[derive(Serialize)]
pub struct ResizeMouse {
    x: i32,
    down: bool,
}

#[tauri::command]
pub fn browser_resize_mouse(main: Webview) -> Result<ResizeMouse, String> {
    let hwnd = main.window().hwnd().map_err(|error| error.to_string())?;
    let mut point = POINT::default();
    // Mouse capture in the main WebView can be lost over the native browser child.
    unsafe {
        if GetCursorPos(&mut point) == 0 || ScreenToClient(hwnd.0, &mut point) == 0 {
            return Err("Не удалось получить положение указателя.".into());
        }
        let button = if GetSystemMetrics(SM_SWAPBUTTON) == 0 {
            VK_LBUTTON
        } else {
            VK_RBUTTON
        };
        Ok(ResizeMouse {
            x: point.x,
            down: GetAsyncKeyState(i32::from(button)) < 0,
        })
    }
}

fn browser_label(tab_id: &str) -> Result<String, String> {
    if tab_id.len() != 36
        || !tab_id
            .bytes()
            .all(|part| part.is_ascii_hexdigit() || part == b'-')
    {
        return Err("Некорректная вкладка браузера.".into());
    }
    Ok(format!("browser-tab-{tab_id}"))
}

fn child_tab(app: &AppHandle, tab_id: &str) -> Result<Webview, String> {
    app.get_webview(&browser_label(tab_id)?)
        .ok_or_else(|| "Вкладка браузера закрыта.".into())
}

#[tauri::command]
pub fn browser_close_tab(app: AppHandle, tab_id: String) -> Result<(), String> {
    app.get_webview(&browser_label(&tab_id)?)
        .map_or(Ok(()), |child| {
            child.close().map_err(|error| error.to_string())
        })
}

#[derive(Deserialize)]
pub struct Bounds {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

fn allowed_url(url: &Url, dev_url: Option<&Url>) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some_and(|host| {
            !matches!(
                host.trim_end_matches('.'),
                "tauri.localhost" | "ipc.localhost" | "asset.localhost"
            )
        })
        && !dev_url.is_some_and(|dev_url| dev_url.origin() == url.origin())
}

#[tauri::command]
pub async fn browser_layout(
    main: Webview,
    bounds: Option<Bounds>,
    tab_id: String,
    initial_url: Option<String>,
) -> Result<(), String> {
    let app = main.app_handle();
    let label = browser_label(&tab_id)?;
    let existing = app.get_webview(&label);
    let Some(bounds) = bounds else {
        return existing.map_or(Ok(()), |child| {
            child.hide().map_err(|error| error.to_string())
        });
    };
    let position = PhysicalPosition::new(bounds.x, bounds.y);
    let size = PhysicalSize::new(bounds.width, bounds.height);
    if let Some(child) = existing {
        child
            .set_bounds(Rect {
                position: position.into(),
                size: size.into(),
            })
            .and_then(|()| child.show())
            .map_err(|error| error.to_string())?;
        return Ok(());
    }

    let dev_url = app.config().build.dev_url.clone();
    let profile = app
        .path()
        .app_local_data_dir()
        .map_err(|error| error.to_string())?
        .join("browser-profile");
    let blank = Url::parse("about:blank").expect("valid blank URL");
    let restore = initial_url
        .and_then(|url| Url::parse(&url).ok())
        .filter(|url| allowed_url(url, dev_url.as_ref()));
    let popup_app = app.clone();
    let popup_label = label.clone();
    let popup_dev_url = dev_url.clone();
    let builder = WebviewBuilder::new(label, WebviewUrl::External(blank.clone()))
        .data_directory(profile)
        .on_navigation(move |url| *url == blank || allowed_url(url, dev_url.as_ref()))
        .on_new_window(move |url, _| {
            if allowed_url(&url, popup_dev_url.as_ref()) {
                let app = popup_app.clone();
                let label = popup_label.clone();
                // Queue navigation from a worker to avoid re-entering WebView2's callback.
                tauri::async_runtime::spawn(async move {
                    if let Some(child) = app.get_webview(&label) {
                        let _ = child.navigate(url);
                    }
                });
            }
            NewWindowResponse::Deny
        });
    let child = main
        .window()
        .add_child(builder, position, size)
        .map_err(|error| error.to_string())?;

    // Configure the browser on the UI thread before allowing navigation away from about:blank.
    let (send, mut receive) = tauri::async_runtime::channel(1);
    let configured = child.with_webview(move |platform| {
        let result = unsafe {
            platform.controller().CoreWebView2().and_then(|engine| {
                let settings = engine.Settings()?;
                settings.SetIsWebMessageEnabled(false)?;
                settings.SetAreDevToolsEnabled(true)
            })
        };
        let _ = send.try_send(result.map_err(|error| error.to_string()));
    });
    let result = match configured {
        Ok(()) => receive
            .recv()
            .await
            .ok_or_else(|| "WebView2 недоступен".to_string())
            .and_then(|result| result),
        Err(error) => Err(error.to_string()),
    };
    if result.is_err() {
        let _ = child.close();
    }
    result?;
    if let Some(url) = restore {
        child.navigate(url).map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Action {
    Navigate { url: String },
    Back,
    Forward,
    Reload,
    Devtools,
    Status,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    url: String,
    can_go_back: bool,
    can_go_forward: bool,
}

#[tauri::command]
pub async fn browser_action(
    app: AppHandle,
    tab_id: String,
    action: Action,
) -> Result<Status, String> {
    let child = child_tab(&app, &tab_id)?;
    let action = match action {
        Action::Navigate { url } => {
            let url = Url::parse(&url).map_err(|_| "Некорректный адрес")?;
            if !allowed_url(&url, app.config().build.dev_url.as_ref()) {
                return Err("Откройте внешний адрес HTTP или HTTPS".into());
            }
            child.navigate(url).map_err(|error| error.to_string())?;
            Action::Status
        }
        action => action,
    };

    // Chromium's toolbar history can skip entries reached through a scripted link click.
    // Traverse actual entries of this WebView, retaining same-document navigation as well.
    let history =
        page::devtools_call(&child, "Page.getNavigationHistory", serde_json::json!({})).await?;
    let entries = history["entries"]
        .as_array()
        .ok_or("История вкладки недоступна.")?;
    let index = history["currentIndex"]
        .as_u64()
        .ok_or("История вкладки недоступна.")? as usize;
    let entry_id = |index: usize| entries.get(index).and_then(|entry| entry["id"].as_i64());
    let back = index.checked_sub(1).and_then(entry_id);
    let forward = entry_id(index + 1);
    match action {
        Action::Back | Action::Forward => {
            let target = if matches!(action, Action::Back) {
                back
            } else {
                forward
            };
            if let Some(id) = target {
                page::devtools_call(
                    &child,
                    "Page.navigateToHistoryEntry",
                    serde_json::json!({ "entryId": id }),
                )
                .await?;
            }
        }
        Action::Reload => child.reload().map_err(|error| error.to_string())?,
        Action::Devtools => {
            let (send, receive) = tokio::sync::oneshot::channel();
            child
                .with_webview(move |platform| {
                    let result = unsafe {
                        platform
                            .controller()
                            .CoreWebView2()
                            .and_then(|engine| engine.OpenDevToolsWindow())
                    };
                    let _ = send.send(result.map_err(|error| error.to_string()));
                })
                .map_err(|error| error.to_string())?;
            receive.await.map_err(|_| "WebView2 недоступен")??;
        }
        _ => {}
    }
    let url = child.url().map_err(|error| error.to_string())?.to_string();
    Ok(Status {
        url,
        can_go_back: back.is_some(),
        can_go_forward: forward.is_some(),
    })
}
