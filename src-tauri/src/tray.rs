//! Native fallback menu. Interactive controls live in the shared tray webview.
use crate::{error::AppError, store::AppState};
use tauri::{
    menu::{Menu, MenuBuilder},
    tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconEvent},
    Emitter, Manager,
};
use tauri_plugin_opener::OpenerExt;

pub const TRAY_ID: &str = "cc-switch";

fn language() -> String {
    crate::settings::get_settings()
        .language
        .or_else(sys_locale::get_locale)
        .unwrap_or_else(|| "en".into())
}

pub(crate) fn create_tray_menu(app: &tauri::AppHandle) -> Result<Menu<tauri::Wry>, AppError> {
    let lang = language().to_lowercase();
    let labels = if lang.starts_with("zh-tw") || lang.starts_with("zh-hk") || lang.contains("hant")
    {
        ["開啟快速面板", "開啟主介面", "開啟官方網站", "退出"]
    } else if lang.starts_with("zh") {
        ["打开快捷面板", "打开主界面", "打开官方网站", "退出"]
    } else if lang.starts_with("ja") {
        [
            "クイックパネル",
            "メインウィンドウを開く",
            "公式サイト",
            "終了",
        ]
    } else {
        [
            "Open quick panel",
            "Open main window",
            "Official website",
            "Quit",
        ]
    };
    MenuBuilder::new(app)
        .text("quick_panel", labels[0])
        .text("show_main", labels[1])
        .text("open_website", labels[2])
        .separator()
        .text("quit", labels[3])
        .build()
        .map_err(|_| AppError::Message("Unable to build tray menu".into()))
}

pub fn refresh_tray_menu(app: &tauri::AppHandle) {
    if app.try_state::<AppState>().is_some() && update_native_menu(app).is_err() {
        log::warn!("Unable to refresh tray menu");
    }
    schedule_tray_refresh(app);
}

pub(crate) fn update_native_menu(app: &tauri::AppHandle) -> Result<bool, AppError> {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return Ok(false);
    };
    // macOS builds the menu on demand in the current language.
    #[cfg(not(target_os = "macos"))]
    tray.set_menu(Some(create_tray_menu(app)?))
        .map_err(|_| AppError::Message("Unable to refresh tray menu".into()))?;
    #[cfg(target_os = "macos")]
    let _ = tray;
    Ok(true)
}

#[derive(Debug, PartialEq, Eq)]
enum ClickAction {
    TogglePanel,
    #[cfg(target_os = "macos")]
    ShowMenu,
}

fn click_action(event: &TrayIconEvent) -> Option<ClickAction> {
    match event {
        TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } => Some(ClickAction::TogglePanel),
        #[cfg(target_os = "macos")]
        TrayIconEvent::Click {
            button: MouseButton::Right,
            button_state: MouseButtonState::Down,
            ..
        } => Some(ClickAction::ShowMenu),
        _ => None,
    }
}

pub(crate) fn handle_tray_icon_event(tray: &TrayIcon, event: TrayIconEvent) {
    match click_action(&event) {
        Some(ClickAction::TogglePanel) => crate::tray_panel::toggle(tray.app_handle())
            .unwrap_or_else(|_| log::warn!("Unable to open tray panel")),
        #[cfg(target_os = "macos")]
        Some(ClickAction::ShowMenu) => {
            let tray = tray.clone();
            let app = tray.app_handle().clone();
            // Leave Tauri's tray event callback before tracking a native menu.
            tauri::async_runtime::spawn(async move {
                if app
                    .run_on_main_thread(move || {
                        if show_native_menu(&tray).is_err() {
                            log::warn!("Unable to open tray menu");
                        }
                    })
                    .is_err()
                {
                    log::warn!("Unable to schedule tray menu");
                }
            });
        }
        None => {}
    }
}

#[cfg(target_os = "macos")]
fn show_native_menu(tray: &TrayIcon) -> Result<(), AppError> {
    tray.set_menu(Some(create_tray_menu(tray.app_handle())?))
        .map_err(|_| AppError::Message("Unable to prepare tray menu".into()))?;
    let shown = tray.with_inner_tray_icon(|inner| {
        let Some(mtm) = objc2::MainThreadMarker::new() else {
            return false;
        };
        let Some(button) = inner.ns_status_item().and_then(|item| item.button(mtm)) else {
            return false;
        };
        // SAFETY: The status button is retained and is used on the AppKit thread.
        unsafe { button.performClick(None) };
        true
    });
    // Leaving a menu attached lets AppKit handle a subsequent primary click.
    tray.set_menu(None::<Menu<tauri::Wry>>)
        .map_err(|_| AppError::Message("Unable to detach tray menu".into()))?;
    match shown {
        Ok(true) => Ok(()),
        _ => Err(AppError::Message("Unable to show tray menu".into())),
    }
}

pub fn schedule_tray_refresh(app: &tauri::AppHandle) {
    let _ = app.emit("tray-panel-refresh", ());
}

pub fn handle_tray_menu_event(app: &tauri::AppHandle, id: &str) {
    match id {
        "quick_panel" => {
            let _ = crate::tray_panel::toggle(app);
        }
        "show_main" => {
            let _ = show_main(app);
        }
        "open_website" => {
            let _ = app
                .opener()
                .open_url("https://www.varyai.net/", None::<String>);
        }
        "quit" => app.exit(0),
        _ => {}
    }
}

pub(crate) fn show_main(app: &tauri::AppHandle) -> Result<(), String> {
    if app.get_webview_window("main").is_none() {
        crate::lightweight::exit_lightweight_mode(app)?;
    }
    if let Some(window) = app.get_webview_window("main") {
        #[cfg(target_os = "windows")]
        let _ = window.set_skip_taskbar(false);
        let _ = window.unminimize();
        window.show().map_err(|_| "trayPanel.failed".to_string())?;
        let _ = window.set_focus();
        #[cfg(target_os = "linux")]
        crate::linux_fix::nudge_main_window(window);
        #[cfg(target_os = "macos")]
        apply_tray_policy(app, true);
    }
    Ok(())
}

pub(crate) fn menu_bar_icon() -> tauri::Result<tauri::image::Image<'static>> {
    tauri::image::Image::from_bytes(include_bytes!(
        "../icons/tray/macos/statusbar_template_3x.png"
    ))
}

#[cfg(target_os = "macos")]
pub fn apply_tray_policy(app: &tauri::AppHandle, dock_visible: bool) {
    use tauri::ActivationPolicy;

    let desired_policy = if dock_visible {
        ActivationPolicy::Regular
    } else {
        ActivationPolicy::Accessory
    };

    if let Err(err) = app.set_activation_policy(desired_policy) {
        log::warn!("设置激活策略失败: {err}");
    }

    if dock_visible {
        if let Err(err) = app.run_on_main_thread(|| {
            use objc2::{AllocAnyThread, MainThreadMarker};
            use objc2_app_kit::{NSApplication, NSImage};
            use objc2_foundation::NSData;

            let Some(main_thread) = MainThreadMarker::new() else {
                log::warn!("无法在主线程恢复 Dock 图标");
                return;
            };
            let data = NSData::with_bytes(include_bytes!("../icons/icon.png"));
            let Some(icon) = NSImage::initWithData(NSImage::alloc(), &data) else {
                log::warn!("无法解码 Dock 图标");
                return;
            };
            unsafe {
                NSApplication::sharedApplication(main_thread).setApplicationIconImage(Some(&icon));
            }
        }) {
            log::warn!("恢复 Dock 图标失败: {err}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::{PhysicalPosition, PhysicalSize, Rect};

    #[cfg(target_os = "macos")]
    #[test]
    fn menu_bar_template_has_a_single_ink_color_and_a_transparent_prompt() {
        let icon = menu_bar_icon().expect("decode menu bar template");
        assert_eq!((icon.width(), icon.height()), (54, 54));
        for pixel in icon.rgba().chunks_exact(4).filter(|p| p[3] != 0) {
            assert_eq!(&pixel[..3], &[0, 0, 0]);
        }
        let alpha = |x: usize, y: usize| icon.rgba()[(y * 54 + x) * 4 + 3];
        assert_eq!(alpha(27, 27), 255);
        assert_eq!(alpha(19, 30), 0);
        assert_eq!(alpha(36, 37), 0);
    }

    #[test]
    fn tray_clicks_select_the_panel_or_the_native_menu_once() {
        let click = |button, button_state| TrayIconEvent::Click {
            id: TRAY_ID.into(),
            position: PhysicalPosition::new(10.0, 10.0),
            rect: Rect {
                position: PhysicalPosition::new(0, 0).into(),
                size: PhysicalSize::new(20, 20).into(),
            },
            button,
            button_state,
        };
        assert_eq!(
            click_action(&click(MouseButton::Left, MouseButtonState::Up)),
            Some(ClickAction::TogglePanel)
        );
        assert_eq!(
            click_action(&click(MouseButton::Left, MouseButtonState::Down)),
            None
        );
        assert_eq!(
            click_action(&click(MouseButton::Right, MouseButtonState::Up)),
            None
        );
        assert_eq!(
            click_action(&click(MouseButton::Middle, MouseButtonState::Up)),
            None
        );
        let right = click(MouseButton::Right, MouseButtonState::Down);
        #[cfg(target_os = "macos")]
        assert_eq!(click_action(&right), Some(ClickAction::ShowMenu));
        #[cfg(not(target_os = "macos"))]
        assert_eq!(click_action(&right), None);
    }
}
