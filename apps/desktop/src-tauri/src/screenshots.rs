use crate::capture_folders::CaptureFolder;
use crate::screen_pixels::{DesktopBounds, ScreenPixels};
use std::{io::Write, mem::size_of, path::PathBuf, ptr::null_mut, sync::Mutex, time::Duration};
use tauri::{
    ipc::{InvokeBody, Request, Response},
    AppHandle, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Window,
    WindowEvent,
};
use tokio::sync::oneshot;
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Dwm::{DwmFlush, DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED},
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
    selection: Mutex<Option<Selection>>,
}

struct Selection {
    hide_main: bool,
    video: bool,
    frame_requested: bool,
    bounds: Option<DesktopBounds>,
    ready: Option<oneshot::Sender<Result<(), String>>>,
    result: Option<oneshot::Sender<Option<DesktopBounds>>>,
}

struct Frame {
    x: i32,
    y: i32,
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

impl Frame {
    fn capture() -> Result<Self, String> {
        let bounds = DesktopBounds::desktop();
        let mut screen = ScreenPixels::new(bounds)?;
        let pixels = screen.read(false)?.to_vec();
        Ok(Self {
            x: bounds.x,
            y: bounds.y,
            width: bounds.width as usize,
            height: bounds.height as usize,
            pixels,
        })
    }

    fn bitmap(&self) -> Vec<u8> {
        let size = self.pixels.len();
        let mut bitmap = vec![0; 54];
        bitmap[0..2].copy_from_slice(b"BM");
        bitmap[2..6].copy_from_slice(&((54 + size) as u32).to_le_bytes());
        bitmap[10..14].copy_from_slice(&54u32.to_le_bytes());
        bitmap[14..18].copy_from_slice(&40u32.to_le_bytes());
        bitmap[18..22].copy_from_slice(&(self.width as i32).to_le_bytes());
        bitmap[22..26].copy_from_slice(&(-(self.height as i32)).to_le_bytes());
        bitmap[26..28].copy_from_slice(&1u16.to_le_bytes());
        bitmap[28..30].copy_from_slice(&32u16.to_le_bytes());
        bitmap.extend_from_slice(&self.pixels);
        bitmap
    }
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
    let selection = select_area(&app, &state, hide_main, video).await;
    if let Some(window) = app.get_webview_window(OVERLAY) {
        let _ = window.destroy();
    }
    if let Ok(mut selection) = state.selection.lock() {
        *selection = None;
    }
    let result = match selection {
        Ok(Some(area)) => crate::video::record(&app, area).await,
        Ok(None) => Ok(None),
        Err(error) => Err(error),
    };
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

async fn select_area(
    app: &AppHandle,
    state: &CaptureState,
    hide_main: bool,
    video: bool,
) -> Result<Option<DesktopBounds>, String> {
    let (ready_sender, ready_receiver) = oneshot::channel();
    let (sender, receiver) = oneshot::channel();
    *state.selection.lock().map_err(|_| "Захват недоступен.")? = Some(Selection {
        hide_main,
        video,
        frame_requested: false,
        bounds: None,
        ready: Some(ready_sender),
        result: Some(sender),
    });
    let url = if video {
        "index.html?screenshot-selection&video"
    } else {
        "index.html?screenshot-selection"
    };
    let overlay = WebviewWindowBuilder::new(app, OVERLAY, WebviewUrl::App(url.into()))
        .title("Выделение области экрана")
        .visible(false)
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .build()
        .map_err(|error| error.to_string())?;
    if let Ok(hwnd) = overlay.hwnd() {
        disable_transitions(hwnd.0 as HWND, true);
    }
    let overlay_app = app.clone();
    overlay.on_window_event(move |event| {
        if matches!(
            event,
            WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed
        ) {
            let _ = finish_screenshot_selection(overlay_app.state());
        }
    });
    tokio::time::timeout(Duration::from_secs(15), ready_receiver)
        .await
        .map_err(|_| "Окно выделения не загрузилось вовремя.".to_string())?
        .map_err(|_| "Окно выделения недоступно.".to_string())??;
    let bounds = state
        .selection
        .lock()
        .map_err(|_| "Захват недоступен.")?
        .as_ref()
        .and_then(|selection| selection.bounds)
        .ok_or("Границы рабочего стола недоступны.")?;
    place_overlay(&overlay, bounds, true).await?;
    overlay.set_focus().map_err(|error| error.to_string())?;
    receiver.await.map_err(|_| "Захват недоступен.".to_string())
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
pub async fn screenshot_selection_frame(app: AppHandle) -> Result<Response, String> {
    let state = app.state::<CaptureState>();
    let hide_main = {
        let mut selection = state.selection.lock().map_err(|_| "Захват недоступен.")?;
        let selection = selection.as_mut().ok_or("Захват недоступен.")?;
        if selection.frame_requested {
            return Err("Снимок для выделения уже запрошен.".into());
        }
        selection.frame_requested = true;
        selection.hide_main
    };

    if hide_main {
        let main = app
            .get_window("main")
            .ok_or("Окно приложения недоступно.")?;
        set_main_visible(&main, false).await?;
    }

    let frame = tauri::async_runtime::spawn_blocking(|| {
        if unsafe { DwmFlush() } < 0 {
            std::thread::sleep(Duration::from_millis(180));
        }
        Frame::capture()
    })
    .await
    .map_err(|error| error.to_string())??;
    let bounds = DesktopBounds {
        x: frame.x,
        y: frame.y,
        width: frame.width as i32,
        height: frame.height as i32,
    };
    let overlay = app
        .get_webview_window(OVERLAY)
        .ok_or("Окно выделения недоступно.")?;
    place_overlay(&overlay, bounds, false).await?;
    let mut selection = state.selection.lock().map_err(|_| "Захват недоступен.")?;
    selection.as_mut().ok_or("Захват недоступен.")?.bounds = Some(bounds);
    Ok(Response::new(frame.bitmap()))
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
    let mut selection = state.selection.lock().map_err(|_| "Захват недоступен.")?;
    if let Some(sender) = selection
        .as_mut()
        .and_then(|selection| selection.ready.take())
    {
        let _ = sender.send(error.map_or(Ok(()), Err));
    }
    Ok(())
}

#[tauri::command]
pub fn finish_screenshot_selection(state: State<'_, CaptureState>) -> Result<(), String> {
    let mut selection = state.selection.lock().map_err(|_| "Захват недоступен.")?;
    if let Some(selection) = selection.as_mut() {
        if let Some(sender) = selection.ready.take() {
            let _ = sender.send(Err("Окно выделения было закрыто.".into()));
        }
        if let Some(sender) = selection.result.take() {
            let _ = sender.send(None);
        }
    }
    Ok(())
}

#[tauri::command]
pub fn confirm_recording_area(
    state: State<'_, CaptureState>,
    area: DesktopBounds,
) -> Result<(), String> {
    let mut guard = state.selection.lock().map_err(|_| "Захват недоступен.")?;
    let selection = guard
        .as_mut()
        .filter(|s| s.video)
        .ok_or("Запись не запрошена.")?;
    let desktop = selection.bounds.ok_or("Рабочий стол недоступен.")?;
    if area.width < 16
        || area.height < 16
        || area.x < 0
        || area.y < 0
        || area.x > desktop.width - area.width
        || area.y > desktop.height - area.height
    {
        return Err("Выделите область размером хотя бы 16 × 16 пикселей.".into());
    }
    let bounds = DesktopBounds {
        x: desktop.x + area.x,
        y: desktop.y + area.y,
        width: area.width & !1,
        height: area.height & !1,
    };
    if let Some(sender) = selection.result.take() {
        let _ = sender.send(Some(bounds));
    }
    Ok(())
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
