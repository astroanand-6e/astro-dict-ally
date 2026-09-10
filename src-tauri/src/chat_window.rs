use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

pub const CHAT_WINDOW_LABEL: &str = "chat";

/// Narrower and taller than the harness workbench: this is a conversation
/// transcript, so vertical room matters and horizontal room does not.
pub const CHAT_WIDTH: f64 = 520.0;
pub const CHAT_HEIGHT: f64 = 720.0;

/// Opens Surface B — the assistant chat window — or brings it to the front if
/// it is already open.
///
/// This is a deliberately separate window from the dictation overlay, not a
/// panel inside it. `docs/PRODUCT-SURFACES.md` (T-092) requires the assistant
/// to have its own invocation and its own visual affordance so a user can
/// always tell which surface they are talking to; sharing a window would make
/// "am I dictating or am I asking?" a guess.
pub fn open_or_focus_chat(app: &AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window(CHAT_WINDOW_LABEL) {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
        return Ok(());
    }

    let mut builder = WebviewWindowBuilder::new(
        app,
        CHAT_WINDOW_LABEL,
        WebviewUrl::App("src/chat/index.html".into()),
    )
    .title("Astro — Assistant")
    .inner_size(CHAT_WIDTH, CHAT_HEIGHT)
    .min_inner_size(380.0, 420.0)
    .resizable(true)
    .maximizable(true)
    .minimizable(true)
    .visible(true);

    if let Some(data_dir) = crate::portable::data_dir() {
        builder = builder.data_directory(data_dir.join("webview"));
    }

    builder
        .build()
        .map_err(|e| format!("Failed to create chat window: {}", e))?;

    log::info!("Created assistant chat window");
    Ok(())
}
