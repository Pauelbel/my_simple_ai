use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    App, Emitter, Manager,
};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

pub(super) fn set_recording(app: &tauri::AppHandle, recording: bool) {
    if let Some(tray) = app.tray_by_id("main-tray") {
        if recording {
            let mut pixels = vec![0u8; 24 * 24 * 4];
            for y in 0..24i32 {
                for x in 0..24i32 {
                    let radius = (2 * x - 23).pow(2) + (2 * y - 23).pow(2);
                    if radius <= 22 * 22 {
                        let offset = ((y * 24 + x) * 4) as usize;
                        let color = if radius <= 18 * 18 {
                            [225, 47, 51, 255]
                        } else {
                            [255; 4]
                        };
                        pixels[offset..offset + 4].copy_from_slice(&color);
                    }
                }
            }
            let _ = tray.set_icon(Some(tauri::image::Image::new_owned(pixels, 24, 24)));
            let _ = tray.set_tooltip(Some("My Simple AI · Идёт запись экрана"));
        } else {
            let _ = tray.set_icon(app.default_window_icon().cloned());
            let _ = tray.set_tooltip(Some(&app.package_info().name));
        }
    }
}

pub(super) fn install(app: &App) -> tauri::Result<()> {
    let screenshot = MenuItem::with_id(
        app,
        "tray-screenshot",
        "Сделать скриншот",
        true,
        None::<&str>,
    )?;
    let record = MenuItem::with_id(
        app,
        "tray-record-area",
        "Записать область",
        true,
        None::<&str>,
    )?;
    let exit = MenuItem::with_id(app, "tray-exit", "Выход", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&screenshot, &record, &exit])?;
    let mut tray = TrayIconBuilder::with_id("main-tray")
        .tooltip(&app.package_info().name)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            action @ ("tray-screenshot" | "tray-record-area") => {
                let video = action == "tray-record-area";
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    let result = if video {
                        crate::screenshots::record_screen_video(app.clone())
                            .await
                            .map(|_| ())
                    } else {
                        crate::screenshots::capture_screenshot(app.clone()).await
                    };
                    if let Err(error) = result {
                        app.dialog()
                            .message(error)
                            .title(if video {
                                "Запись видео"
                            } else {
                                "Скриншот"
                            })
                            .kind(MessageDialogKind::Error)
                            .show(|_| {});
                    }
                });
            }
            "tray-exit" => {
                let _ = app.emit_to("main", "tray-exit-requested", ());
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                if let Some(window) = tray.app_handle().get_window("main") {
                    let _ = window.show();
                    let _ = window.unminimize();
                    let _ = window.set_focus();
                }
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}
