use crate::{
    capture_folders::CaptureFolder,
    screen_pixels::{DesktopBounds, ScreenPixels},
};
use std::{
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr,
    sync::{mpsc, Mutex},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tokio::sync::{oneshot, watch};
use windows::{
    core::{GUID, PCWSTR},
    Win32::{
        Media::MediaFoundation::*,
        System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED},
    },
};

const FPS: u32 = 30;
const TICKS_PER_SECOND: i64 = 10_000_000;

#[derive(Default)]
pub(super) struct RecordingState(Mutex<Option<Session>>);

struct Session {
    stop: mpsc::Sender<()>,
    saved: watch::Receiver<Option<bool>>,
    shown: Option<oneshot::Sender<Result<(), String>>>,
    begin: Option<oneshot::Sender<StartRecording>>,
    panel: DesktopBounds,
}

struct StartRecording {
    show_clicks: bool,
    started: oneshot::Sender<()>,
}

#[tauri::command]
pub(super) fn videos_folder(app: AppHandle) -> Result<PathBuf, String> {
    CaptureFolder::Videos.resolve(&app)
}

#[tauri::command]
pub(super) async fn choose_videos_folder(app: AppHandle) -> Result<Option<PathBuf>, String> {
    CaptureFolder::Videos.choose(app).await
}

#[tauri::command]
pub(super) fn open_videos_folder(app: AppHandle) -> Result<(), String> {
    CaptureFolder::Videos.open(&app)
}

pub(super) fn request_stop(
    state: &RecordingState,
) -> Result<Option<watch::Receiver<Option<bool>>>, String> {
    let mut guard = state.0.lock().map_err(|_| "Состояние записи недоступно.")?;
    let Some(session) = guard.as_mut() else {
        return Ok(None);
    };
    session.shown.take();
    session.begin.take();
    let _ = session.stop.send(());
    Ok(Some(session.saved.clone()))
}

#[tauri::command]
pub(super) async fn stop_video_recording(app: AppHandle) -> Result<(), String> {
    if let Some(mut saved) = request_stop(&app.state())? {
        saved
            .wait_for(Option::is_some)
            .await
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub(super) async fn show_recording_controls(
    window: WebviewWindow,
    state: State<'_, RecordingState>,
) -> Result<bool, String> {
    let (panel, mut saved, shown) = {
        let mut guard = state.0.lock().map_err(|_| "Состояние записи недоступно.")?;
        let session = guard.as_mut().ok_or("Запись уже закрыта.")?;
        (session.panel, session.saved.clone(), session.shown.take())
    };
    if let Some(shown) = shown {
        let result = crate::recording_controls::show(&window, panel).await;
        let _ = shown.send(result.clone());
        result?;
    }
    let outcome = saved
        .wait_for(Option::is_some)
        .await
        .map_err(|error| error.to_string())?;
    Ok(outcome.unwrap_or(false))
}

#[tauri::command]
pub(super) async fn begin_video_recording(
    state: State<'_, RecordingState>,
    show_clicks: Option<bool>,
) -> Result<(), String> {
    let (started, ready) = oneshot::channel();
    state
        .0
        .lock()
        .map_err(|_| "Состояние записи недоступно.")?
        .as_mut()
        .and_then(|session| session.begin.take())
        .ok_or("Запуск записи отменён.")?
        .send(StartRecording {
            show_clicks: show_clicks.unwrap_or(false),
            started,
        })
        .map_err(|_| "Запись уже закрыта.")?;
    ready
        .await
        .map_err(|_| "Видеозапись не началась.".to_string())
}

pub(super) async fn record(app: &AppHandle, area: DesktopBounds) -> Result<Option<String>, String> {
    let folder = CaptureFolder::Videos.resolve(app)?;
    let panel = crate::recording_controls::panel_bounds(app, area)?;
    let state = app.state::<RecordingState>();
    let (stop, receiver) = mpsc::channel();
    let (finished, saved) = watch::channel(None);
    let (shown, panel_ready) = oneshot::channel();
    let (begin, start_request) = oneshot::channel();
    {
        let mut guard = state.0.lock().map_err(|_| "Состояние записи недоступно.")?;
        if guard.is_some() {
            return Err("Запись уже идёт.".into());
        }
        *guard = Some(Session {
            stop,
            saved,
            shown: Some(shown),
            begin: Some(begin),
            panel,
        });
    }
    let result = async {
        crate::recording_controls::create(app, area).await?;
        let ready = tokio::time::timeout(Duration::from_secs(30), panel_ready)
            .await
            .map_err(|_| "Панель записи не загрузилась вовремя.")?;
        let Ok(ready) = ready else { return Ok(None) };
        ready?;
        // Only loading the panel has a deadline. The user can prepare for as long as needed.
        let Ok(request) = start_request.await else {
            return Ok(None);
        };
        let _click_highlight = if request.show_clicks {
            Some(crate::click_highlight::ClickHighlight::start(app, area).await?)
        } else {
            None
        };
        crate::tray::set_recording(app, true);
        tauri::async_runtime::spawn_blocking(move || {
            record_file(&folder, area, &receiver, request.started)
        })
        .await
        .map_err(|error| error.to_string())?
        .map(Some)
    }
    .await;
    crate::tray::set_recording(app, false);
    crate::recording_controls::close_outline(app);
    let saved = matches!(&result, Ok(Some(_)));
    finished.send_replace(Some(saved));
    if saved {
        tokio::time::sleep(Duration::from_millis(1800)).await;
    }
    if let Some(controls) = app.get_window(crate::recording_controls::CONTROLS) {
        let _ = controls.destroy();
    }
    *state.0.lock().map_err(|_| "Состояние записи недоступно.")? = None;
    result
}

struct MediaRuntime;

impl MediaRuntime {
    fn start() -> windows::core::Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            if let Err(error) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                CoUninitialize();
                return Err(error);
            }
        }
        Ok(Self)
    }
}

impl Drop for MediaRuntime {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

struct Encoder {
    writer: IMFSinkWriter,
    stream: u32,
}

fn video_type(format: &GUID, width: u32, height: u32) -> windows::core::Result<IMFMediaType> {
    unsafe {
        let media = MFCreateMediaType()?;
        media.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        media.SetGUID(&MF_MT_SUBTYPE, format)?;
        media.SetUINT64(
            &MF_MT_FRAME_SIZE,
            (u64::from(width) << 32) | u64::from(height),
        )?;
        media.SetUINT64(&MF_MT_FRAME_RATE, (u64::from(FPS) << 32) | 1)?;
        media.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1)?;
        media.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        Ok(media)
    }
}

impl Encoder {
    fn open(path: &Path, width: u32, height: u32) -> windows::core::Result<Self> {
        let filename: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe {
            let writer = MFCreateSinkWriterFromURL(PCWSTR(filename.as_ptr()), None, None)?;
            let output = video_type(&MFVideoFormat_H264, width, height)?;
            output.SetUINT32(
                &MF_MT_AVG_BITRATE,
                (width * height * 3).clamp(240_000, 32_000_000),
            )?;
            output.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
            let stream = writer.AddStream(&output)?;
            let input = video_type(&MFVideoFormat_RGB32, width, height)?;
            input.SetUINT32(&MF_MT_DEFAULT_STRIDE, width * 4)?;
            let mut attributes = None;
            MFCreateAttributes(&mut attributes, 2)?;
            let quality = attributes.unwrap();
            quality.SetUINT32(
                &CODECAPI_AVEncCommonRateControlMode,
                eAVEncCommonRateControlMode_Quality.0 as u32,
            )?;
            quality.SetUINT32(&CODECAPI_AVEncCommonQuality, 82)?;
            writer
                .SetInputMediaType(stream, &input, &quality)
                .or_else(|_| writer.SetInputMediaType(stream, &input, None))?;
            writer.BeginWriting()?;
            Ok(Self { writer, stream })
        }
    }

    fn write(&self, pixels: &[u8], start: i64, duration: i64) -> windows::core::Result<()> {
        unsafe {
            let buffer = MFCreateMemoryBuffer(pixels.len() as u32)?;
            let mut data = ptr::null_mut();
            buffer.Lock(&mut data, None, None)?;
            ptr::copy_nonoverlapping(pixels.as_ptr(), data, pixels.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(pixels.len() as u32)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(start)?;
            sample.SetSampleDuration(duration.max(1))?;
            self.writer.WriteSample(self.stream, &sample)
        }
    }
}

fn record_file(
    folder: &Path,
    area: DesktopBounds,
    stop: &mpsc::Receiver<()>,
    started_signal: oneshot::Sender<()>,
) -> Result<String, String> {
    let _runtime = MediaRuntime::start()
        .map_err(|error| format!("Не удалось запустить видеокодек Windows: {error}"))?;
    let mut screen = ScreenPixels::new(area)?;
    let temp = tempfile::Builder::new()
        .prefix("Запись-")
        .suffix(".partial.mp4")
        .tempfile_in(folder)
        .map_err(|error| error.to_string())?
        .into_temp_path();
    let encoder = Encoder::open(&temp, area.width as u32, area.height as u32)
        .map_err(|error| format!("Не удалось открыть кодек H.264 для этой области: {error}"))?;
    let mut previous = screen.read(true)?.to_vec();
    let started = Instant::now();
    let _ = started_signal.send(());
    let interval = Duration::from_nanos(1_000_000_000 / u64::from(FPS));
    let mut next = started + interval;
    let mut last_time = 0;
    loop {
        let stopping = !matches!(
            stop.recv_timeout(next.saturating_duration_since(Instant::now())),
            Err(mpsc::RecvTimeoutError::Timeout)
        );
        let now = Instant::now();
        let time = (now.duration_since(started).as_nanos() / 100) as i64;
        if stopping {
            encoder
                .write(&previous, last_time, time - last_time)
                .map_err(|e| e.to_string())?;
            break;
        }
        let pixels = screen.read(true)?;
        // Keep real elapsed time while encoding unchanged desktop frames only once per second.
        if pixels != previous || time - last_time >= TICKS_PER_SECOND {
            encoder
                .write(&previous, last_time, time - last_time)
                .map_err(|e| e.to_string())?;
            previous.copy_from_slice(pixels);
            last_time = time;
        }
        next = (next + interval).max(now + Duration::from_millis(1));
    }
    unsafe { encoder.writer.Finalize() }
        .map_err(|error| format!("Не удалось завершить MP4: {error}"))?;
    drop(encoder);
    let filename = temp
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_suffix(".partial.mp4"))
        .ok_or("Недопустимое имя файла.")?;
    let name = format!("{filename}.mp4");
    temp.persist_noclobber(folder.join(&name))
        .map_err(|error| error.to_string())?;
    Ok(name)
}
