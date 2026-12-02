mod glow;

use crate::{recording_controls::CONTROLS, screen_pixels::DesktopBounds};
use std::{
    cell::{Cell, RefCell},
    io,
    ptr::{null, null_mut},
};
use tauri::{AppHandle, Manager};
use tokio::sync::oneshot;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::PtInRect,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

const FLASH: u32 = WM_APP + 1;
const FRAME_MS: u32 = 16;

#[derive(Clone, Copy)]
struct Monitor {
    window: HWND,
    panel: HWND,
    hook: HHOOK,
    area: DesktopBounds,
}

// The low-level mouse callback and the marker window belong to the same UI thread.
thread_local! {
    static MONITOR: Cell<Option<Monitor>> = const { Cell::new(None) };
    static ANIMATION: RefCell<Option<glow::Animation>> = const { RefCell::new(None) };
}

pub(super) struct ClickHighlight(AppHandle);

impl ClickHighlight {
    pub(super) async fn start(app: &AppHandle, area: DesktopBounds) -> Result<Self, String> {
        let panel = app.get_window(CONTROLS).ok_or("Панель записи закрыта.")?;
        let (send, ready) = oneshot::channel();
        app.run_on_main_thread(move || {
            let result = (|| {
                let hwnd = panel.hwnd().map_err(|e| e.to_string())?.0 as HWND;
                let scale = panel.scale_factor().map_err(|e| e.to_string())?;
                install(hwnd, area, (44.0 * scale).round() as i32)
                    .map_err(|e| format!("Не удалось включить подсветку кликов: {e}"))
            })();
            let _ = send.send(result);
        })
        .map_err(|e| e.to_string())?;
        ready.await.map_err(|e| e.to_string())??;
        Ok(Self(app.clone()))
    }
}

impl Drop for ClickHighlight {
    fn drop(&mut self) {
        let _ = self.0.run_on_main_thread(uninstall);
    }
}

fn install(panel: HWND, area: DesktopBounds, size: i32) -> io::Result<()> {
    let animation = glow::Animation::new(area, size)?;
    unsafe {
        let instance = GetModuleHandleW(null());
        let window = CreateWindowExW(
            0,
            windows_sys::w!("STATIC"),
            windows_sys::w!("Анимация кликов"),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            null_mut(),
            instance,
            null(),
        );
        if window.is_null() {
            return Err(io::Error::last_os_error());
        }
        let setup = SetWindowSubclass(window, Some(marker_proc), 1, 0) != 0;
        let hook = if setup {
            SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_down), instance, 0)
        } else {
            null_mut()
        };
        if hook.is_null() {
            let error = io::Error::last_os_error();
            DestroyWindow(window);
            return Err(error);
        }
        ANIMATION.with(|slot| slot.replace(Some(animation)));
        MONITOR.set(Some(Monitor {
            window,
            panel,
            hook,
            area,
        }));
        Ok(())
    }
}

fn uninstall() {
    if let Some(monitor) = MONITOR.take() {
        unsafe {
            UnhookWindowsHookEx(monitor.hook);
            KillTimer(monitor.window, 1);
            ANIMATION.with(|slot| slot.take());
            DestroyWindow(monitor.window);
        }
    }
}

unsafe extern "system" fn mouse_down(code: i32, event: WPARAM, data: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32
        && matches!(
            event as u32,
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
        )
    {
        if let Some(m) = MONITOR.get() {
            let pt = (*(data as *const MSLLHOOKSTRUCT)).pt;
            let a = m.area;
            let mut panel = RECT::default();
            if pt.x >= a.x
                && pt.x < a.x + a.width
                && pt.y >= a.y
                && pt.y < a.y + a.height
                && !(GetWindowRect(m.panel, &mut panel) != 0 && PtInRect(&panel, pt) != 0)
            {
                PostMessageW(m.window, FLASH, pt.x as WPARAM, pt.y as LPARAM);
            }
        }
    }
    CallNextHookEx(null_mut(), code, event, data)
}

unsafe extern "system" fn marker_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    match msg {
        FLASH => ANIMATION.with_borrow_mut(|state| {
            if let Some(animation) = state {
                if animation.add(POINT {
                    x: wp as i32,
                    y: lp as i32,
                }) && SetTimer(hwnd, 1, FRAME_MS, None) == 0
                {
                    animation.clear();
                }
            }
        }),
        WM_TIMER if wp == 1 => ANIMATION.with_borrow_mut(|state| {
            if !state.as_mut().is_some_and(|animation| animation.frame()) {
                KillTimer(hwnd, 1);
            }
        }),
        _ => return DefSubclassProc(hwnd, msg, wp, lp),
    }
    0
}
