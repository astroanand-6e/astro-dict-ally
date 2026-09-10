use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

pub const HARNESS_WIDTH: f64 = 1120.0;
pub const HARNESS_HEIGHT: f64 = 760.0;

/// Opens the dedicated Harness workbench window or brings it to the front if already open
pub fn open_or_focus_harness(app: &AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("harness") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
        return Ok(());
    }

    let mut builder = WebviewWindowBuilder::new(
        app,
        "harness",
        WebviewUrl::App("src/harness/index.html".into()),
    )
    .title("Astro — Evaluation & CUA Harness")
    .inner_size(HARNESS_WIDTH, HARNESS_HEIGHT)
    .min_inner_size(900.0, 600.0)
    .resizable(true)
    .maximizable(true)
    .minimizable(true)
    .visible(true);

    if let Some(data_dir) = crate::portable::data_dir() {
        builder = builder.data_directory(data_dir.join("webview"));
    }

    builder
        .build()
        .map_err(|e| format!("Failed to create harness window: {}", e))?;

    log::info!("Created dedicated Harness window");
    Ok(())
}
