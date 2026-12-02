use crate::screen_pixels::DesktopBounds;
use std::{
    io,
    mem::size_of,
    ptr::{null, null_mut},
    slice,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, SIZE},
    Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA,
        AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC,
        HGDIOBJ,
    },
    UI::WindowsAndMessaging::*,
};

const DURATION: Duration = Duration::from_millis(1200);
const MAX_ACTIVE: usize = 32;
const KEYFRAMES: [(f32, f32, f32); 5] = [
    // Fraction of duration, scale, opacity.
    (0.0, 0.26, 0.0),
    (0.05, 0.55, 1.0),
    (0.25, 1.12, 1.0),
    (0.45, 0.97, 0.8),
    (1.0, 1.18, 0.0),
];

fn motion(progress: f32) -> (f32, f32) {
    for pair in KEYFRAMES.windows(2) {
        let (t0, s0, a0) = pair[0];
        let (t1, s1, a1) = pair[1];
        if progress <= t1 {
            let t = (progress - t0) / (t1 - t0);
            let eased = 1.0 - (1.0 - t).powi(3);
            return (s0 + (s1 - s0) * eased, a0 + (a1 - a0) * eased);
        }
    }
    (1.18, 0.0)
}

// One top-down premultiplied BGRA surface serves all the small layered windows on the UI thread.
struct Surface {
    side: i32,
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u32,
}

impl Surface {
    fn new(side: i32) -> io::Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: side,
                biHeight: -side,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let mut s = Self {
                side,
                dc: CreateCompatibleDC(null_mut()),
                bitmap: null_mut(),
                previous: null_mut(),
                bits: null_mut(),
            };
            if s.dc.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut bits = null_mut();
            s.bitmap = CreateDIBSection(s.dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if s.bitmap.is_null() || bits.is_null() {
                return Err(io::Error::last_os_error());
            }
            s.previous = SelectObject(s.dc, s.bitmap);
            if s.previous.is_null() {
                return Err(io::Error::last_os_error());
            }
            s.bits = bits.cast();
            Ok(s)
        }
    }

    fn draw(&mut self, radius: f32) {
        let side = self.side as usize;
        let center = (self.side as f32 - 1.0) * 0.5;
        let pixels = unsafe { slice::from_raw_parts_mut(self.bits, side * side) };
        // A 44 px core and an 8 px soft shadow grow together.
        let blur = radius * (8.0 / 22.0);
        for (y, row) in pixels.chunks_exact_mut(side).enumerate() {
            let dy = y as f32 - center;
            for (x, pixel) in row.iter_mut().enumerate() {
                let dx = x as f32 - center;
                let distance = (dx * dx + dy * dy).sqrt();
                let t = distance / (radius * std::f32::consts::SQRT_2);
                let mix = (t / 0.35).min(1.0);
                let core = (0.90 - 0.25 * mix)
                    * (1.0 - (t - 0.35).max(0.0) / 0.40).max(0.0)
                    * (radius - distance + 0.5).clamp(0.0, 1.0);
                let shadow_t = ((radius + blur - distance) / (2.0 * blur)).clamp(0.0, 1.0);
                let shadow = 0.25 * shadow_t * shadow_t * (3.0 - 2.0 * shadow_t) * (1.0 - core);
                let alpha = core + shadow;
                let blue = ((180.0 + 37.0 * mix) * core + 217.0 * shadow).round() as u32;
                let green = ((75.0 + 30.0 * mix) * core + 105.0 * shadow).round() as u32;
                *pixel = ((255.0 * alpha).round() as u32) << 24 | green << 8 | blue;
            }
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            if !self.previous.is_null() {
                SelectObject(self.dc, self.previous);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
        }
    }
}

struct Pulse {
    window: HWND,
    started: Instant,
    destination: POINT,
    source: POINT,
    size: SIZE,
}

impl Drop for Pulse {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.window);
        }
    }
}

pub(super) struct Animation {
    area: DesktopBounds,
    diameter: i32,
    surface: Surface,
    pulses: Vec<Pulse>,
}

impl Animation {
    pub(super) fn new(area: DesktopBounds, diameter: i32) -> io::Result<Self> {
        let side = 2 * (diameter as f32 * (30.0 / 44.0) * 1.18).ceil() as i32;
        Ok(Self {
            area,
            diameter,
            surface: Surface::new(side)?,
            pulses: Vec::new(),
        })
    }

    pub(super) fn add(&mut self, pt: POINT) -> bool {
        let side = self.surface.side;
        let left = pt.x - side / 2;
        let top = pt.y - side / 2;
        let a = self.area;
        let destination = POINT {
            x: left.max(a.x),
            y: top.max(a.y),
        };
        let source = POINT {
            x: destination.x - left,
            y: destination.y - top,
        };
        let size = SIZE {
            cx: (left + side).min(a.x + a.width) - destination.x,
            cy: (top + side).min(a.y + a.height) - destination.y,
        };
        if size.cx <= 0 || size.cy <= 0 {
            return false;
        }
        let window = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST,
                windows_sys::w!("STATIC"),
                windows_sys::w!("Подсветка клика"),
                WS_POPUP,
                destination.x,
                destination.y,
                size.cx,
                size.cy,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            )
        };
        if window.is_null() {
            return false;
        }
        if self.pulses.len() >= MAX_ACTIVE {
            self.pulses.remove(0);
        }
        self.pulses.push(Pulse {
            window,
            started: Instant::now(),
            destination,
            source,
            size,
        });
        self.pulses.len() == 1
    }

    pub(super) fn frame(&mut self) -> bool {
        let now = Instant::now();
        self.pulses
            .retain(|p| now.duration_since(p.started) < DURATION);
        for p in &self.pulses {
            let progress = now.duration_since(p.started).as_secs_f32() / DURATION.as_secs_f32();
            let (scale, opacity) = motion(progress);
            self.surface.draw(self.diameter as f32 * 0.5 * scale);
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: (opacity * 255.0).round() as u8,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            unsafe {
                if UpdateLayeredWindow(
                    p.window,
                    null_mut(),
                    &p.destination,
                    &p.size,
                    self.surface.dc,
                    &p.source,
                    0,
                    &blend,
                    ULW_ALPHA,
                ) != 0
                    && IsWindowVisible(p.window) == 0
                {
                    ShowWindow(p.window, SW_SHOWNOACTIVATE);
                }
            }
        }
        !self.pulses.is_empty()
    }

    pub(super) fn clear(&mut self) {
        self.pulses.clear();
    }
}
