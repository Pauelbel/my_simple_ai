use std::{mem::size_of, ptr::null_mut, slice};
use windows_sys::Win32::{
    Graphics::Gdi::{
        BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC,
        ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, CAPTUREBLT, DIB_RGB_COLORS, HDC,
        HGDIOBJ, SRCCOPY,
    },
    UI::WindowsAndMessaging::{
        DrawIconEx, GetCursorInfo, GetIconInfo, GetSystemMetrics, CURSORINFO, CURSOR_SHOWING,
        DI_NORMAL, ICONINFO, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
    },
};

#[derive(Clone, Copy, serde::Deserialize)]
pub(super) struct DesktopBounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl DesktopBounds {
    pub fn desktop() -> Self {
        unsafe {
            Self {
                x: GetSystemMetrics(SM_XVIRTUALSCREEN),
                y: GetSystemMetrics(SM_YVIRTUALSCREEN),
                width: GetSystemMetrics(SM_CXVIRTUALSCREEN),
                height: GetSystemMetrics(SM_CYVIRTUALSCREEN),
            }
        }
    }
}

pub(super) struct ScreenPixels {
    bounds: DesktopBounds,
    screen: HDC,
    memory: HDC,
    bitmap: HGDIOBJ,
    previous: HGDIOBJ,
    pixels: *mut u8,
    length: usize,
}

impl ScreenPixels {
    pub fn dc(&self) -> HDC {
        self.memory
    }

    pub fn pixels(&self) -> &[u8] {
        unsafe { slice::from_raw_parts(self.pixels, self.length) }
    }

    pub fn new(bounds: DesktopBounds) -> Result<Self, String> {
        let count = i64::from(bounds.width) * i64::from(bounds.height);
        if bounds.width <= 0 || bounds.height <= 0 || count > 64_000_000 {
            return Err("Размер области захвата не поддерживается.".into());
        }
        unsafe {
            let screen = GetDC(null_mut());
            if screen.is_null() {
                return Err("Рабочий стол недоступен.".into());
            }
            let mut capture = Self {
                bounds,
                screen,
                memory: CreateCompatibleDC(screen),
                bitmap: null_mut(),
                previous: null_mut(),
                pixels: null_mut(),
                length: count as usize * 4,
            };
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: bounds.width,
                biHeight: -bounds.height,
                biPlanes: 1,
                biBitCount: 32,
                ..std::mem::zeroed()
            };
            let mut bits = null_mut();
            capture.bitmap =
                CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if capture.memory.is_null() || capture.bitmap.is_null() || bits.is_null() {
                return Err("Не удалось создать буфер захвата.".into());
            }
            capture.pixels = bits.cast();
            capture.previous = SelectObject(capture.memory, capture.bitmap);
            if capture.previous.is_null() {
                return Err("Не удалось подготовить захват.".into());
            }
            Ok(capture)
        }
    }

    pub fn read(&mut self, cursor: bool) -> Result<&[u8], String> {
        let b = self.bounds;
        unsafe {
            if BitBlt(
                self.memory,
                0,
                0,
                b.width,
                b.height,
                self.screen,
                b.x,
                b.y,
                SRCCOPY | CAPTUREBLT,
            ) == 0
            {
                return Err("Не удалось прочитать изображение экрана.".into());
            }
            if cursor {
                self.draw_cursor();
            }
            GdiFlush();
            Ok(self.pixels())
        }
    }

    fn draw_cursor(&self) {
        unsafe {
            let mut cursor: CURSORINFO = std::mem::zeroed();
            cursor.cbSize = size_of::<CURSORINFO>() as u32;
            if GetCursorInfo(&mut cursor) == 0 || cursor.flags != CURSOR_SHOWING {
                return;
            }
            let mut icon: ICONINFO = std::mem::zeroed();
            if GetIconInfo(cursor.hCursor, &mut icon) != 0 {
                DrawIconEx(
                    self.memory,
                    cursor.ptScreenPos.x - self.bounds.x - icon.xHotspot as i32,
                    cursor.ptScreenPos.y - self.bounds.y - icon.yHotspot as i32,
                    cursor.hCursor,
                    0,
                    0,
                    0,
                    null_mut(),
                    DI_NORMAL,
                );
                if !icon.hbmColor.is_null() {
                    DeleteObject(icon.hbmColor);
                }
                if !icon.hbmMask.is_null() {
                    DeleteObject(icon.hbmMask);
                }
            }
        }
    }
}

impl Drop for ScreenPixels {
    fn drop(&mut self) {
        unsafe {
            if !self.previous.is_null() {
                SelectObject(self.memory, self.previous);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            if !self.memory.is_null() {
                DeleteDC(self.memory);
            }
            ReleaseDC(null_mut(), self.screen);
        }
    }
}
