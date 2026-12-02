use crate::screen_pixels::{DesktopBounds, ScreenPixels};
use std::{cell::RefCell, io, mem::size_of, ptr::null_mut};
use tauri::{window::WindowBuilder, AppHandle, Manager};
use tokio::sync::oneshot;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::{
        Dwm::{DwmFlush, DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND},
        Gdi::*,
    },
    UI::{
        Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, SetFocus, VK_ESCAPE},
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

const PICKER_WINDOW: &str = "region-picker";

pub(super) struct Choice {
    pub desktop: DesktopBounds,
    pub area: DesktopBounds,
    pub bitmap: Option<Vec<u8>>,
}

pub(super) struct Session {
    pub choice: oneshot::Receiver<Choice>,
    pub closed: oneshot::Receiver<()>,
}

// The HWND and both DIBs stay on Tauri's per-monitor-DPI-aware UI thread.
thread_local! {
    static PICKER: RefCell<Option<Picker>> = const { RefCell::new(None) };
}

struct Picker {
    hwnd: HWND,
    desktop: DesktopBounds,
    original: ScreenPixels,
    dim: ScreenPixels,
    anchor: Option<POINT>,
    rect: RECT,
    video: bool,
    choice: Option<oneshot::Sender<Choice>>,
    // Dropping the picker also cancels a screenshot editor that is still loading.
    _closed: oneshot::Sender<()>,
}

fn last_error() -> String {
    io::Error::last_os_error().to_string()
}

pub(super) async fn on_ui<T: Send + 'static>(
    app: &AppHandle,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let (send, receive) = oneshot::channel();
    app.run_on_main_thread(move || {
        let _ = send.send(work());
    })
    .map_err(|e| e.to_string())?;
    receive.await.map_err(|e| e.to_string())?
}

pub(super) async fn open(app: &AppHandle, video: bool) -> Result<Session, String> {
    let window = WindowBuilder::new(app, PICKER_WINDOW)
        .title("Выделение области экрана")
        .visible(false)
        .focused(false)
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .build()
        .map_err(|e| e.to_string())?;
    let result = on_ui(app, move || unsafe {
        // Wait for the hidden main window or dismissed tray menu to leave the composed desktop.
        DwmFlush();
        let d = DesktopBounds::desktop();
        let mut original = ScreenPixels::new(d)?;
        original.read(false)?;
        let dim = ScreenPixels::new(d)?;
        // The system rectangular snip retained 40% of each test color. Blend once per capture.
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: 102,
            ..Default::default()
        };
        if PatBlt(dim.dc(), 0, 0, d.width, d.height, BLACKNESS) == 0
            || AlphaBlend(
                dim.dc(),
                0,
                0,
                d.width,
                d.height,
                original.dc(),
                0,
                0,
                d.width,
                d.height,
                blend,
            ) == 0
        {
            return Err("Не удалось подготовить фон выделения.".into());
        }
        let hwnd = window.hwnd().map_err(|e| e.to_string())?.0 as HWND;
        super::position_overlay(hwnd, d)?;
        if SetWindowSubclass(hwnd, Some(window_proc), 1, 0) == 0 {
            return Err(last_error());
        }
        super::disable_transitions(hwnd, true);
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&DWMWCP_DONOTROUND as *const i32).cast(),
            size_of::<i32>() as u32,
        );
        let (send, choice) = oneshot::channel();
        let (closed_signal, closed) = oneshot::channel();
        PICKER.with_borrow_mut(|p| {
            *p = Some(Picker {
                hwnd,
                desktop: d,
                original,
                dim,
                anchor: None,
                rect: RECT::default(),
                video,
                choice: Some(send),
                _closed: closed_signal,
            })
        });
        // Populate the redirection surface at its final physical size before revealing it.
        let dc = GetDC(hwnd);
        if !dc.is_null() {
            PICKER.with_borrow(|p| {
                if let Some(p) = p {
                    p.paint(
                        dc,
                        RECT {
                            left: 0,
                            top: 0,
                            right: d.width,
                            bottom: d.height,
                        },
                    );
                }
            });
            ReleaseDC(hwnd, dc);
        }
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
        Ok(Session { choice, closed })
    })
    .await;
    if result.is_err() {
        close(app).await?;
    }
    result
}

pub(super) async fn close(app: &AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_window(PICKER_WINDOW) {
        on_ui(app, move || window.destroy().map_err(|e| e.to_string())).await?;
    }
    Ok(())
}

fn selection(a: POINT, b: POINT, d: DesktopBounds) -> RECT {
    let axis = |a: i32, b: i32, limit: i32| {
        let lo = a.min(b).clamp(0, limit);
        let hi = a.max(b).clamp(0, limit);
        (
            lo,
            if lo < hi && hi == limit - 1 {
                limit
            } else {
                hi
            },
        )
    };
    let (left, right) = axis(a.x, b.x, d.width);
    let (top, bottom) = axis(a.y, b.y, d.height);
    RECT {
        left,
        top,
        right,
        bottom,
    }
}

impl Picker {
    fn move_to(&mut self, r: RECT) {
        let old = self.rect;
        self.rect = r;
        // Only the strips swept by the four edges (including their one-pixel outlines) changed.
        let strip = |a: i32, b: i32, lo: i32, hi: i32, vertical: bool| {
            if a == b {
                return;
            }
            let (start, end) = (a.min(b) - 1, a.max(b) + 1);
            let dirty = if vertical {
                RECT {
                    left: start,
                    top: lo,
                    right: end,
                    bottom: hi,
                }
            } else {
                RECT {
                    left: lo,
                    top: start,
                    right: hi,
                    bottom: end,
                }
            };
            unsafe {
                InvalidateRect(self.hwnd, &dirty, 0);
            }
        };
        let (t, b) = (old.top.min(r.top), old.bottom.max(r.bottom));
        let (l, h) = (old.left.min(r.left), old.right.max(r.right));
        strip(old.left, r.left, t, b, true);
        strip(old.right, r.right, t, b, true);
        strip(old.top, r.top, l, h, false);
        strip(old.bottom, r.bottom, l, h, false);
    }

    unsafe fn paint(&self, dc: HDC, dirty: RECT) {
        let r = self.rect;
        let blit = |src: HDC, x: i32, y: i32, right: i32, bottom: i32| {
            if right > x && bottom > y {
                BitBlt(dc, x, y, right - x, bottom - y, src, x, y, SRCCOPY);
            }
        };
        // Each pixel comes directly from one cached surface. No background erase or transient dim interior.
        let (l, t, h, b) = (
            r.left.max(dirty.left),
            r.top.max(dirty.top),
            r.right.min(dirty.right),
            r.bottom.min(dirty.bottom),
        );
        if l >= h || t >= b {
            blit(
                self.dim.dc(),
                dirty.left,
                dirty.top,
                dirty.right,
                dirty.bottom,
            );
            return;
        }
        blit(self.dim.dc(), dirty.left, dirty.top, dirty.right, t);
        blit(self.dim.dc(), dirty.left, b, dirty.right, dirty.bottom);
        blit(self.dim.dc(), dirty.left, t, l, b);
        blit(self.dim.dc(), h, t, dirty.right, b);
        blit(self.original.dc(), l, t, h, b);
        FrameRect(dc, &r, GetStockObject(WHITE_BRUSH));
    }

    fn finish(&mut self) {
        let r = self.rect;
        let (mut width, mut height) = (r.right - r.left, r.bottom - r.top);
        let min = if self.video { 16 } else { 2 };
        if width < min || height < min {
            self.move_to(RECT::default());
            return;
        }
        if self.video {
            width &= !1;
            height &= !1;
        }
        if let Some(send) = self.choice.take() {
            let area = DesktopBounds {
                x: self.desktop.x + r.left,
                y: self.desktop.y + r.top,
                width,
                height,
            };
            let bitmap = (!self.video).then(|| bitmap(self.desktop, self.original.pixels()));
            let _ = send.send(Choice {
                desktop: self.desktop,
                area,
                bitmap,
            });
        }
    }
}

fn bitmap(d: DesktopBounds, pixels: &[u8]) -> Vec<u8> {
    let mut bmp = Vec::with_capacity(54 + pixels.len());
    bmp.resize(54, 0);
    bmp[0..2].copy_from_slice(b"BM");
    bmp[2..6].copy_from_slice(&((54 + pixels.len()) as u32).to_le_bytes());
    bmp[10..14].copy_from_slice(&54u32.to_le_bytes());
    bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
    bmp[18..22].copy_from_slice(&d.width.to_le_bytes());
    bmp[22..26].copy_from_slice(&(-d.height).to_le_bytes());
    bmp[26..28].copy_from_slice(&1u16.to_le_bytes());
    bmp[28..30].copy_from_slice(&32u16.to_le_bytes());
    bmp.extend_from_slice(pixels);
    bmp
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    let point = POINT {
        x: lp as i16 as i32,
        y: (lp >> 16) as i16 as i32,
    };
    match msg {
        WM_ERASEBKGND => return 1,
        WM_SETCURSOR => {
            SetCursor(LoadCursorW(null_mut(), IDC_CROSS));
            return 1;
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            PICKER.with_borrow(|p| {
                if let Some(p) = p {
                    p.paint(dc, ps.rcPaint);
                }
            });
            EndPaint(hwnd, &ps);
        }
        WM_LBUTTONDOWN => {
            let drag = PICKER.with_borrow_mut(|p| {
                let Some(p) = p.as_mut().filter(|p| p.choice.is_some()) else {
                    return false;
                };
                p.anchor = Some(point);
                p.rect = selection(point, point, p.desktop);
                true
            });
            if drag {
                SetCapture(hwnd);
            }
        }
        WM_MOUSEMOVE | WM_LBUTTONUP => {
            PICKER.with_borrow_mut(|p| {
                if let Some(p) = p {
                    if let Some(a) = p.anchor {
                        p.move_to(selection(a, point, p.desktop));
                        if msg == WM_LBUTTONUP {
                            p.anchor = None;
                            p.finish();
                        }
                    }
                }
            });
            if msg == WM_LBUTTONUP {
                ReleaseCapture();
            }
        }
        WM_CAPTURECHANGED => PICKER.with_borrow_mut(|p| {
            if let Some(p) = p {
                if p.anchor.take().is_some() {
                    p.move_to(RECT::default());
                }
            }
        }),
        WM_KEYDOWN if wp == VK_ESCAPE as usize => {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
        WM_DISPLAYCHANGE => {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
        WM_NCDESTROY => {
            PICKER.with_borrow_mut(|p| {
                p.take();
            });
            return DefSubclassProc(hwnd, msg, wp, lp);
        }
        _ => return DefSubclassProc(hwnd, msg, wp, lp),
    }
    0
}
