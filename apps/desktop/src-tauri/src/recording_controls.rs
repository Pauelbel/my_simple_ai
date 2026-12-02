use crate::screen_pixels::DesktopBounds;
use std::io;
use tauri::{
    window::{Color, WindowBuilder},
    AppHandle, Manager, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};
use tokio::sync::oneshot;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::{
        CombineRgn, CreateFontW, CreateRectRgn, CreateRoundRectRgn, DeleteObject, DrawTextW,
        FillRect, GetStockObject, OffsetRgn, RedrawWindow, SelectObject, SetBkMode, SetTextColor,
        SetWindowRgn, ANTIALIASED_QUALITY, BLACK_BRUSH, DEFAULT_CHARSET, DT_CENTER, DT_SINGLELINE,
        DT_VCENTER, FW_BOLD, HDC, RDW_ERASE, RDW_INVALIDATE, RDW_UPDATENOW, RGN_DIFF, RGN_OR,
        TRANSPARENT,
    },
    UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
    UI::WindowsAndMessaging::{
        GetClientRect, SetLayeredWindowAttributes, SetWindowDisplayAffinity, SetWindowPos,
        HWND_TOPMOST, LWA_ALPHA, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
        WDA_EXCLUDEFROMCAPTURE, WM_ERASEBKGND,
    },
};

pub(super) const CONTROLS: &str = "recording-controls";
const OUTLINE: &str = "recording-outline";

fn panel_bounds(
    window: &WebviewWindow,
    area: DesktopBounds,
    size: PhysicalSize<u32>,
) -> Result<DesktopBounds, String> {
    let monitor = window
        .monitor_from_point(
            (area.x + area.width / 2) as f64,
            (area.y + area.height / 2) as f64,
        )
        .map_err(|error| error.to_string())?
        .ok_or("Монитор для панели записи недоступен.")?;
    let scale = monitor.scale_factor();
    let work = monitor.work_area();
    let left = work.position.x;
    let top = work.position.y;
    let right = left + work.size.width as i32;
    let bottom = top + work.size.height as i32;
    let from_scale = window.scale_factor().map_err(|error| error.to_string())?;
    let width = (f64::from(size.width) * scale / from_scale)
        .ceil()
        .clamp(1.0, f64::from(work.size.width)) as i32;
    let height = (f64::from(size.height) * scale / from_scale)
        .ceil()
        .clamp(1.0, f64::from(work.size.height)) as i32;
    let gap = (8.0 * scale).round() as i32;
    let inset_x = gap.min((area.width - width).max(0));
    let inset_y = gap.min((area.height - height).max(0));
    Ok(DesktopBounds {
        x: (area.x + inset_x).clamp(left, (right - width).max(left)),
        y: (area.y + inset_y).clamp(top, (bottom - height).max(top)),
        width,
        height,
    })
}

fn exclude_from_capture(hwnd: HWND) -> Result<(), String> {
    if unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) } == 0 {
        return Err(format!(
            "Не удалось исключить панель записи из видео: {}",
            io::Error::last_os_error()
        ));
    }
    Ok(())
}

fn countdown_bounds(width: i32, height: i32) -> RECT {
    let short_side = width.min(height);
    let side = (short_side / 3)
        .clamp(72, 196)
        .min(short_side.saturating_sub(4).max(0));
    let left = (width - side) / 2;
    let top = (height - side) / 2;
    RECT {
        left,
        top,
        right: left + side,
        bottom: top + side,
    }
}

fn set_outline_region(hwnd: HWND, countdown: bool) -> Result<(), String> {
    let (window, client) = crate::screenshots::overlay_rects(hwnd)?;
    let (width, height) = (client.width, client.height);
    unsafe {
        let outer = CreateRectRgn(0, 0, width, height);
        let inner = CreateRectRgn(2, 2, width - 2, height - 2);
        let mut ready =
            !outer.is_null() && !inner.is_null() && CombineRgn(outer, outer, inner, RGN_DIFF) != 0;
        DeleteObject(inner);
        if ready && countdown {
            let r = countdown_bounds(width, height);
            let corner_diameter = (r.right - r.left) / 4;
            let square = CreateRoundRectRgn(
                r.left,
                r.top,
                r.right,
                r.bottom,
                corner_diameter,
                corner_diameter,
            );
            ready = !square.is_null() && CombineRgn(outer, outer, square, RGN_OR) != 0;
            DeleteObject(square);
        }
        // SetWindowRgn uses window-relative coordinates; GDI paints in the client area.
        if ready {
            ready = OffsetRgn(outer, client.x - window.left, client.y - window.top) != 0;
        }
        // After SetWindowRgn succeeds, Windows owns the outer region.
        if !ready || SetWindowRgn(hwnd, outer, 1) == 0 {
            DeleteObject(outer);
            return Err("Не удалось создать границу области записи.".into());
        }
    }
    Ok(())
}

unsafe extern "system" fn paint_countdown(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    digit: usize,
) -> LRESULT {
    let result = DefSubclassProc(hwnd, msg, wp, lp);
    if msg != WM_ERASEBKGND {
        return result;
    }
    let mut client = RECT::default();
    if GetClientRect(hwnd, &mut client) == 0 {
        return result;
    }
    let dc = wp as HDC;
    let mut r = countdown_bounds(client.right, client.bottom);
    FillRect(dc, &r, GetStockObject(BLACK_BRUSH));
    let font = CreateFontW(
        -(r.bottom - r.top) * 2 / 3,
        0,
        0,
        0,
        FW_BOLD as i32,
        0,
        0,
        0,
        u32::from(DEFAULT_CHARSET),
        0,
        0,
        u32::from(ANTIALIASED_QUALITY),
        0,
        windows_sys::w!("Segoe UI"),
    );
    let previous_font = SelectObject(dc, font);
    let previous_mode = SetBkMode(dc, TRANSPARENT as i32);
    let previous_color = SetTextColor(dc, 0x00ffffff);
    let character = u16::from(b'0') + digit as u16;
    DrawTextW(
        dc,
        &character,
        1,
        &mut r,
        DT_SINGLELINE | DT_CENTER | DT_VCENTER,
    );
    SetTextColor(dc, previous_color);
    SetBkMode(dc, previous_mode);
    SelectObject(dc, previous_font);
    DeleteObject(font);
    1
}

#[tauri::command]
pub(super) fn set_recording_countdown(app: AppHandle, seconds: u8) -> Result<(), String> {
    if seconds > 3 {
        return Err("Недопустимое значение отсчёта.".into());
    }
    let frame = app.get_window(OUTLINE).ok_or("Область записи закрыта.")?;
    let hwnd = frame.hwnd().map_err(|error| error.to_string())?.0 as HWND;
    unsafe {
        if seconds == 0 {
            RemoveWindowSubclass(hwnd, Some(paint_countdown), 1);
        } else {
            if SetWindowSubclass(hwnd, Some(paint_countdown), 1, seconds.into()) == 0 {
                return Err("Не удалось показать обратный отсчёт.".into());
            }
            // A small selection can overlap the draggable panel. The outline remains click-through.
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        set_outline_region(hwnd, seconds != 0)?;
        RedrawWindow(
            hwnd,
            std::ptr::null(),
            std::ptr::null_mut(),
            RDW_INVALIDATE | RDW_ERASE | RDW_UPDATENOW,
        );
    }
    Ok(())
}

fn show_outline(hwnd: HWND, area: DesktopBounds) -> Result<(), String> {
    // Click-through uses WS_EX_LAYERED. Give the ring an explicit opacity before showing it.
    if unsafe { SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA) } == 0 {
        return Err(format!(
            "Не удалось показать рамку записи: {}",
            io::Error::last_os_error()
        ));
    }
    exclude_from_capture(hwnd)?;
    crate::screenshots::position_overlay(hwnd, area)?;
    set_outline_region(hwnd, false)?;
    unsafe {
        if SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
        ) == 0
        {
            return Err(io::Error::last_os_error().to_string());
        }
        RedrawWindow(
            hwnd,
            std::ptr::null(),
            std::ptr::null_mut(),
            RDW_INVALIDATE | RDW_ERASE | RDW_UPDATENOW,
        );
    }
    Ok(())
}

pub(super) async fn create(app: &AppHandle, area: DesktopBounds) -> Result<(), String> {
    let frame = WindowBuilder::new(app, OUTLINE)
        .title("Граница записи")
        .visible(false)
        .focused(false)
        .focusable(false)
        .decorations(false)
        .resizable(false)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .background_color(Color(255, 215, 54, 255))
        .build()
        .map_err(|error| error.to_string())?;
    frame
        .set_ignore_cursor_events(true)
        .map_err(|error| error.to_string())?;
    let window = frame.clone();
    let (sender, receiver) = oneshot::channel();
    frame
        .run_on_main_thread(move || {
            let result = window
                .hwnd()
                .map_err(|error| error.to_string())
                .and_then(|hwnd| show_outline(hwnd.0 as HWND, area));
            let _ = sender.send(result);
        })
        .map_err(|error| error.to_string())?;
    receiver.await.map_err(|error| error.to_string())??;

    let controls = WebviewWindowBuilder::new(
        app,
        CONTROLS,
        WebviewUrl::App("index.html?recording-controls".into()),
    )
    .title("Управление записью")
    .visible(false)
    .focused(false)
    .decorations(false)
    .resizable(false)
    .shadow(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .background_color(Color(32, 33, 34, 255))
    .build()
    .map_err(|error| error.to_string())?;
    let app = app.clone();
    controls.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            let _ = crate::video::request_stop(&app.state());
        }
    });
    Ok(())
}

pub(super) async fn show(
    window: &WebviewWindow,
    area: DesktopBounds,
    size: PhysicalSize<u32>,
) -> Result<(), String> {
    let bounds = panel_bounds(window, area, size)?;
    exclude_from_capture(window.hwnd().map_err(|error| error.to_string())?.0 as HWND)?;
    crate::screenshots::place_overlay(window, bounds, true).await?;
    window.set_focus().map_err(|error| error.to_string())?;
    window
        .as_ref()
        .set_focus()
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub(super) fn drag_recording_controls(window: WebviewWindow) -> Result<(), String> {
    window.start_dragging().map_err(|error| error.to_string())
}

pub(super) fn close_outline(app: &AppHandle) {
    if let Some(window) = app.get_window(OUTLINE) {
        let _ = window.destroy();
    }
}
