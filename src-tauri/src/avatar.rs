use serde::{Deserialize, Serialize};
use std::ffi::CStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

#[cfg(not(target_os = "macos"))]
use tauri::WebviewWindowBuilder;

#[cfg(target_os = "macos")]
use tauri::WebviewUrl;

#[cfg(target_os = "macos")]
use tauri_nspanel::{tauri_panel, CollectionBehavior, PanelBuilder, PanelLevel, StyleMask};

#[cfg(target_os = "macos")]
tauri_panel! {
    panel!(AvatarOverlayPanel {
        config: {
            can_become_key_window: false,
            is_floating_panel: true
        }
    })
}

pub const AVATAR_WIDTH: f64 = 220.0;
pub const AVATAR_HEIGHT: f64 = 220.0;

static AVATAR_TRACKING_ENABLED: AtomicBool = AtomicBool::new(true);
static AVATAR_VISIBLE: AtomicBool = AtomicBool::new(false);
static LAST_POSITION: Mutex<Option<(f64, f64)>> = Mutex::new(None);

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
pub struct ActiveWindowTarget {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub title: String,
    pub app_name: String,
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
extern "C" {
    fn get_frontmost_window_bounds(
        out_x: *mut f64,
        out_y: *mut f64,
        out_w: *mut f64,
        out_h: *mut f64,
        out_title: *mut *mut std::ffi::c_char,
        out_app_name: *mut *mut std::ffi::c_char,
    ) -> std::ffi::c_int;
    fn free_c_string(str: *mut std::ffi::c_char);
}

/// Query frontmost window and browser tab bounds via macOS accessibility/window list
pub fn query_frontmost_window() -> Option<ActiveWindowTarget> {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    unsafe {
        let mut x: f64 = 0.0;
        let mut y: f64 = 0.0;
        let mut w: f64 = 0.0;
        let mut h: f64 = 0.0;
        let mut c_title: *mut std::ffi::c_char = std::ptr::null_mut();
        let mut c_app_name: *mut std::ffi::c_char = std::ptr::null_mut();

        let ok = get_frontmost_window_bounds(
            &mut x,
            &mut y,
            &mut w,
            &mut h,
            &mut c_title,
            &mut c_app_name,
        );

        if ok != 1 {
            return None;
        }

        let title = if !c_title.is_null() {
            let s = CStr::from_ptr(c_title).to_string_lossy().into_owned();
            free_c_string(c_title);
            s
        } else {
            String::new()
        };

        let app_name = if !c_app_name.is_null() {
            let s = CStr::from_ptr(c_app_name).to_string_lossy().into_owned();
            free_c_string(c_app_name);
            s
        } else {
            String::new()
        };

        // Don't track own app windows
        let app_lower = app_name.to_lowercase();
        if app_lower.contains("astro") || app_lower.contains("handy") {
            return None;
        }

        Some(ActiveWindowTarget {
            x,
            y,
            width: w,
            height: h,
            title,
            app_name,
        })
    }
    #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
    {
        None
    }
}

/// Initialize the windowless avatar companion window/panel
pub fn create_avatar(app_handle: &AppHandle) {
    #[cfg(target_os = "macos")]
    {
        let builder = PanelBuilder::<_, AvatarOverlayPanel>::new(app_handle, "avatar")
            .url(WebviewUrl::App("src/avatar/index.html".into()))
            .title("Astro Avatar")
            .level(PanelLevel::Floating)
            .size(tauri::Size::Logical(tauri::LogicalSize {
                width: AVATAR_WIDTH,
                height: AVATAR_HEIGHT,
            }))
            .has_shadow(false)
            .transparent(true)
            .no_activate(true)
            .corner_radius(0.0)
            .style_mask(StyleMask::empty().borderless().nonactivating_panel())
            .with_window(|w| {
                w.decorations(false)
                    .transparent(true)
                    .focusable(false)
                    .always_on_top(true)
            })
            .collection_behavior(
                CollectionBehavior::new()
                    .can_join_all_spaces()
                    .full_screen_auxiliary(),
            );

        match builder.build() {
            Ok(panel) => {
                panel.hide();
                log::info!("Windowless Avatar NSPanel created successfully");
            }
            Err(e) => {
                log::error!("Failed to create Avatar NSPanel: {}", e);
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        let builder = WebviewWindowBuilder::new(
            app_handle,
            "avatar",
            tauri::WebviewUrl::App("src/avatar/index.html".into()),
        )
        .title("Astro Avatar")
        .resizable(false)
        .inner_size(AVATAR_WIDTH, AVATAR_HEIGHT)
        .shadow(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .transparent(true)
        .focusable(false)
        .visible(false);

        match builder.build() {
            Ok(_) => log::info!("Windowless Avatar window created successfully"),
            Err(e) => log::error!("Failed to create Avatar window: {}", e),
        }
    }

    start_window_tracker(app_handle.clone());
}

/// Show avatar panel
pub fn show_avatar(app_handle: &AppHandle) {
    AVATAR_VISIBLE.store(true, Ordering::Relaxed);
    #[cfg(target_os = "macos")]
    {
        use tauri_nspanel::ManagerExt;
        if let Ok(panel) = app_handle.get_webview_panel("avatar") {
            panel.show();
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        if let Some(win) = app_handle.get_webview_window("avatar") {
            let _ = win.show();
        }
    }
}

/// Hide avatar panel
pub fn hide_avatar(app_handle: &AppHandle) {
    AVATAR_VISIBLE.store(false, Ordering::Relaxed);
    #[cfg(target_os = "macos")]
    {
        use tauri_nspanel::ManagerExt;
        if let Ok(panel) = app_handle.get_webview_panel("avatar") {
            panel.hide();
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        if let Some(win) = app_handle.get_webview_window("avatar") {
            let _ = win.hide();
        }
    }
}

/// Toggle avatar visibility
pub fn toggle_avatar(app_handle: &AppHandle, visible: Option<bool>) -> bool {
    let target = visible.unwrap_or_else(|| !AVATAR_VISIBLE.load(Ordering::Relaxed));
    if target {
        show_avatar(app_handle);
    } else {
        hide_avatar(app_handle);
    }
    target
}

pub fn is_avatar_visible() -> bool {
    AVATAR_VISIBLE.load(Ordering::Relaxed)
}

pub fn set_avatar_tracking(enabled: bool) {
    AVATAR_TRACKING_ENABLED.store(enabled, Ordering::Relaxed);
}

pub fn is_avatar_tracking() -> bool {
    AVATAR_TRACKING_ENABLED.load(Ordering::Relaxed)
}

/// Start background window tracking loop
fn start_window_tracker(app: AppHandle) {
    std::thread::spawn(move || {
        log::info!("Started frontmost window tracking loop for Avatar");
        loop {
            std::thread::sleep(Duration::from_millis(80));

            if !AVATAR_VISIBLE.load(Ordering::Relaxed)
                || !AVATAR_TRACKING_ENABLED.load(Ordering::Relaxed)
            {
                continue;
            }

            if let Some(target) = query_frontmost_window() {
                // Dock near top-right shoulder of active window/tab
                let docked_x = (target.x + target.width - AVATAR_WIDTH - 16.0).max(10.0);
                let docked_y = (target.y + 16.0).max(30.0);

                let should_update = {
                    let mut last = LAST_POSITION.lock().unwrap();
                    match *last {
                        Some((lx, ly)) => {
                            let dx = (lx - docked_x).abs();
                            let dy = (ly - docked_y).abs();
                            if dx > 3.0 || dy > 3.0 {
                                *last = Some((docked_x, docked_y));
                                true
                            } else {
                                false
                            }
                        }
                        None => {
                            *last = Some((docked_x, docked_y));
                            true
                        }
                    }
                };

                if should_update {
                    let handle = app.clone();
                    let target_info = target.clone();
                    let _ = app.run_on_main_thread(move || {
                        if let Some(win) = handle.get_webview_window("avatar") {
                            let _ = win.set_position(tauri::Position::Logical(
                                tauri::LogicalPosition {
                                    x: docked_x,
                                    y: docked_y,
                                },
                            ));
                        }

                        let _ = handle.emit("avatar://target_window", target_info);
                    });
                }
            }
        }
    });
}
