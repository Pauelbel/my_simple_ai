mod picker;

use crate::capture_folders::CaptureFolder;
use crate::screen_pixels::DesktopBounds;
use std::{io::Write, mem::size_of, path::PathBuf, ptr::null_mut, sync::Mutex, time::Duration};
use tauri::{
    ipc::{InvokeBody, Request, Response},
    AppHandle, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Window,
    WindowEvent,
};
use tokio::sync::oneshot;
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED},
    Graphics::Gdi::ClientToScreen,
    UI::WindowsAndMessaging::{
        GetClientRect, GetWindowRect, SetWindowPos, SWP_FRAMECHANGED, SWP_HIDEWINDOW,
        SWP_NOACTIVATE, SWP_NOCOPYBITS, SWP_NOMOVE, SWP_NOSENDCHANGING, SWP_NOSIZE, SWP_NOZORDER,
        SWP_SHOWWINDOW,
    },
};

fn disable_transitions(hwnd: HWND, disabled: bool) {
    let value = i32::from(disabled);
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_TRANSITIONS_FORCEDISABLED as u32,
            (&value as *const i32).cast(),
            size_of::<i32>() as u32,
        );
    }
}

pub const OVERLAY: &str = "screenshot-selection";
const MAX_PIXELS: usize = 64_000_000;

#[derive(Default)]
pub struct CaptureState {
    active: tokio::sync::Mutex<()>,
    editor: Mutex<Option<Editor>>,
}

struct Editor {
    bitmap: Option<Vec<u8>>,
    ready: Option<oneshot::Sender<Result<(), String>>>,
}

#[tauri::command]
pub async fn capture_screenshot(app: AppHandle) -> Result<(), String> {
    capture(app, false).await.map(|_| ())
}

#[tauri::command]
pub async fn record_screen_video(app: AppHandle) -> Result<Option<String>, String> {
    capture(app, true).await
}

async fn capture(app: AppHandle, video: bool) -> Result<Option<String>, String> {
    let state = app.state::<CaptureState>();
    let _active = state.active.try_lock().map_err(|_| "Захват уже открыт.")?;
    let main = app
        .get_window("main")
        .ok_or("Окно приложения недоступно.")?;
    let hide_main = main.is_visible().map_err(|error| error.to_string())?
        && !main.is_minimized().map_err(|error| error.to_string())?;
    let restore_focus = hide_main && main.is_focused().map_err(|error| error.to_string())?;
    let main_transitions = |disabled| {
        if let Ok(hwnd) = main.hwnd() {
            disable_transitions(hwnd.0 as HWND, disabled);
        }
    };
    if hide_main {
        main_transitions(true);
    }
    let result = async {
        if hide_main {
            set_main_visible(&main, false).await?;
        }
        let picker::Session { choice, closed } = picker::open(&app, video).await?;
        let selection = match choice.await {
            Ok(choice) if video => Ok(Some(choice.area)),
            Ok(choice) => edit_screenshot(&app, &state, choice, closed)
                .await
                .map(|_| None),
            Err(_) => Ok(None), // Esc or a display configuration change.
        };
        picker::close(&app).await?;
        match selection? {
            Some(area) => crate::video::record(&app, area).await,
            None => Ok(None),
        }
    }
    .await;
    if !hide_main {
        return result;
    }
    let restored = set_main_visible(&main, true).await;
    if restore_focus && restored.is_ok() {
        let _ = main.set_focus();
    }
    main_transitions(false);
    restored?;
    result
}

async fn edit_screenshot(
    app: &AppHandle,
    state: &CaptureState,
    choice: picker::Choice,
    picker_closed: oneshot::Receiver<()>,
) -> Result<(), String> {
    let d = choice.desktop;
    let a = choice.area;
    let url = format!(
        "index.html?screenshot-selection&x={}&y={}&w={}&h={}",
        a.x - d.x,
        a.y - d.y,
        a.width,
        a.height
    );
    let (ready, loaded) = oneshot::channel();
    let (done, finished) = oneshot::channel::<()>();
    *state.editor.lock().map_err(|_| "Редактор недоступен.")? = Some(Editor {
        bitmap: choice.bitmap,
        ready: Some(ready),
    });
    let result = async {
        let editor = WebviewWindowBuilder::new(app, OVERLAY, WebviewUrl::App(url.into()))
            .title("Редактор снимка")
            .visible(false)
            .focused(false)
            .decorations(false)
            .shadow(false)
            .resizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .build()
            .map_err(|e| e.to_string())?;
        let done = Mutex::new(Some(done));
        editor.on_window_event(move |event| {
            if matches!(event, WindowEvent::Destroyed) {
                if let Ok(mut done) = done.lock() {
                    done.take();
                }
            }
        });
        if let Ok(hwnd) = editor.hwnd() {
            disable_transitions(hwnd.0 as HWND, true);
        }
        let load = async {
            place_overlay(&editor, d, false).await?;
            tokio::time::timeout(Duration::from_secs(15), loaded)
                .await
                .map_err(|_| "Редактор не загрузился вовремя.")?
                .map_err(|_| "Редактор закрыт.")??;
            place_overlay(&editor, d, true).await?;
            editor.set_focus().map_err(|e| e.to_string())
        };
        // Keep the native selection visible and cancellable until the editor is ready to take over.
        let mut finished = finished;
        let abandoned = futures_util::future::select(picker_closed, &mut finished);
        match futures_util::future::select(Box::pin(load), Box::pin(abandoned)).await {
            futures_util::future::Either::Left((result, abandoned)) => {
                result?;
                // Only the editor should remain after the handoff.
                drop(abandoned);
                picker::close(app).await?;
                let _ = finished.await;
            }
            futures_util::future::Either::Right(_) => {}
        }
        Ok(())
    }
    .await;
    if let Some(editor) = app.get_webview_window(OVERLAY) {
        let _ = editor.destroy();
    }
    *state.editor.lock().map_err(|_| "Редактор недоступен.")? = None;
    result
}

// Both rectangles are expressed in physical desktop pixels.
pub(super) fn overlay_rects(hwnd: HWND) -> Result<(RECT, DesktopBounds), String> {
    let mut origin = POINT::default();
    let mut client = RECT::default();
    let mut outer = RECT::default();
    unsafe {
        if GetClientRect(hwnd, &mut client) == 0
            || ClientToScreen(hwnd, &mut origin) == 0
            || GetWindowRect(hwnd, &mut outer) == 0
        {
            return Err(std::io::Error::last_os_error().to_string());
        }
    }
    Ok((
        outer,
        DesktopBounds {
            x: origin.x,
            y: origin.y,
            width: client.right,
            height: client.bottom,
        },
    ))
}

pub(super) fn position_overlay(hwnd: HWND, bounds: DesktopBounds) -> Result<(), String> {
    let position = |x, y, width, height| {
        let flags =
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSENDCHANGING | SWP_NOCOPYBITS | SWP_FRAMECHANGED;
        if unsafe { SetWindowPos(hwnd, null_mut(), x, y, width, height, flags) } == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(())
    };
    position(bounds.x, bounds.y, bounds.width, bounds.height)?;
    // A monitor change can resize the window synchronously during SetWindowPos.
    let (outer, client) = overlay_rects(hwnd)?;
    if (client.x, client.y, client.width, client.height)
        != (bounds.x, bounds.y, bounds.width, bounds.height)
    {
        position(
            bounds.x + (outer.left - client.x),
            bounds.y + (outer.top - client.y),
            bounds.width + (outer.right - outer.left - client.width),
            bounds.height + (outer.bottom - outer.top - client.height),
        )?;
    }
    Ok(())
}

pub(super) async fn place_overlay(
    overlay: &WebviewWindow,
    bounds: DesktopBounds,
    show: bool,
) -> Result<(), String> {
    let window = overlay.clone();
    let (sender, receiver) = oneshot::channel();
    overlay
        .run_on_main_thread(move || {
            let result = window
                .hwnd()
                .map_err(|error| error.to_string())
                .and_then(|hwnd| {
                    let hwnd = hwnd.0 as HWND;
                    position_overlay(hwnd, bounds)?;
                    let flags =
                        SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW;
                    if show && unsafe { SetWindowPos(hwnd, null_mut(), 0, 0, 0, 0, flags) } == 0 {
                        return Err(std::io::Error::last_os_error().to_string());
                    }
                    Ok(())
                });
            let _ = sender.send(result);
        })
        .map_err(|error| error.to_string())?;
    receiver
        .await
        .map_err(|_| "Окно выделения недоступно.".to_string())?
}

#[tauri::command]
pub fn screenshot_selection_frame(state: State<'_, CaptureState>) -> Result<Response, String> {
    state
        .editor
        .lock()
        .map_err(|_| "Редактор недоступен.")?
        .as_mut()
        .and_then(|e| e.bitmap.take())
        .map(Response::new)
        .ok_or_else(|| "Снимок недоступен.".into())
}

async fn set_main_visible(main: &Window, visible: bool) -> Result<(), String> {
    let (sender, receiver) = oneshot::channel();
    let window = main.clone();
    main.run_on_main_thread(move || {
        let result = window
            .hwnd()
            .map_err(|error| error.to_string())
            .and_then(|hwnd| {
                let visibility = if visible {
                    SWP_SHOWWINDOW
                } else {
                    SWP_HIDEWINDOW
                };
                let flags = SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE | visibility;
                if unsafe { SetWindowPos(hwnd.0 as HWND, null_mut(), 0, 0, 0, 0, flags) } == 0 {
                    return Err(std::io::Error::last_os_error().to_string());
                }
                Ok(())
            });
        let _ = sender.send(result);
    })
    .map_err(|error| error.to_string())?;
    receiver
        .await
        .map_err(|_| "Окно приложения недоступно.".to_string())?
}

#[tauri::command]
pub fn screenshot_selection_ready(
    state: State<'_, CaptureState>,
    error: Option<String>,
) -> Result<(), String> {
    if let Some(send) = state
        .editor
        .lock()
        .map_err(|_| "Редактор недоступен.")?
        .as_mut()
        .and_then(|e| e.ready.take())
    {
        let _ = send.send(error.map_or(Ok(()), Err));
    }
    Ok(())
}

#[tauri::command]
pub async fn finish_screenshot_selection(window: WebviewWindow) -> Result<(), String> {
    window.destroy().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn screenshots_folder(app: AppHandle) -> Result<PathBuf, String> {
    CaptureFolder::Screenshots.resolve(&app)
}

#[tauri::command]
pub async fn choose_screenshots_folder(app: AppHandle) -> Result<Option<PathBuf>, String> {
    CaptureFolder::Screenshots.choose(app).await
}

#[tauri::command]
pub fn open_screenshots_folder(app: AppHandle) -> Result<(), String> {
    CaptureFolder::Screenshots.open(&app)
}

#[tauri::command]
pub fn save_screenshot(app: AppHandle, request: Request<'_>) -> Result<String, String> {
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err("Снимок недоступен.".into());
    };
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.len() > MAX_PIXELS * 4 + 1024 * 1024 {
        return Err("Недопустимый PNG.".into());
    }
    let mut file = tempfile::Builder::new()
        .prefix("Скриншот-")
        .suffix(".png")
        .tempfile_in(CaptureFolder::Screenshots.resolve(&app)?)
        .map_err(|error| error.to_string())?;
    file.write_all(bytes).map_err(|error| error.to_string())?;
    let (_, path) = file.keep().map_err(|error| error.to_string())?;
    Ok(path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned())
}
