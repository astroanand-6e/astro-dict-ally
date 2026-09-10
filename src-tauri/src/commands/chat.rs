//! Tauri commands for Surface B — the assistant chat window.
//!
//! The one job here is to turn `HttpChatClient::stream_reply`'s blocking,
//! callback-driven stream into Tauri events that reach the chat window as
//! they arrive. Everything else (parsing, cancellation, server lifecycle)
//! lives in `managers::chat_client`.

use crate::chat_window::CHAT_WINDOW_LABEL;
use crate::managers::chat_client::{ChatStreamEvent, HttpChatClient};
use crate::settings::get_settings;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};

/// Event name the chat window listens on. One event per frame.
pub const CHAT_STREAM_EVENT: &str = "chat-stream-event";

/// Cap on a single turn's generation. Matches the server's own default so the
/// two do not silently disagree about how long a reply may be.
const DEFAULT_MAX_TOKENS: u32 = 300;

#[tauri::command]
#[specta::specta]
pub fn open_chat_window(app: AppHandle) -> Result<(), String> {
    crate::chat_window::open_or_focus_chat(&app)
}

/// Sends one message and streams the reply back as `CHAT_STREAM_EVENT`s.
///
/// Returns as soon as the turn is *started*, not when it finishes: the reply
/// arrives through events, so awaiting this command would put the caller back
/// to waiting for the whole turn — exactly the latency streaming exists to
/// remove.
#[tauri::command]
#[specta::specta]
pub fn chat_send_message(
    app: AppHandle,
    text: String,
    image_path: Option<String>,
) -> Result<(), String> {
    let settings = get_settings(&app);
    if !settings.s2s_enabled {
        return Err(
            "The assistant is turned off. Enable it in Settings to send messages.".to_string(),
        );
    }
    if text.trim().is_empty() {
        return Err("Nothing to send.".to_string());
    }

    let client = app
        .try_state::<Arc<HttpChatClient>>()
        .ok_or_else(|| "Reply client is not available".to_string())?
        .inner()
        .clone();

    // `stream_reply` blocks for the length of the turn, so it must not run on
    // the command thread — and `spawn_blocking` rather than `spawn` because
    // it is blocking I/O, not async work.
    tauri::async_runtime::spawn_blocking(move || {
        let emit_target = app.clone();
        let emit = move |event: ChatStreamEvent| {
            if let Err(e) = emit_target.emit_to(CHAT_WINDOW_LABEL, CHAT_STREAM_EVENT, &event) {
                log::warn!("Failed to emit chat stream event: {}", e);
            }
        };

        let autostart_command = settings.s2s_http_autostart_command.clone();
        let autostart_cwd = settings.s2s_http_autostart_cwd.clone();
        if let Err(e) = client.ensure_running(&autostart_command, &autostart_cwd) {
            // Delivered as an in-stream error rather than a command failure so
            // the window shows it in the conversation, where the user is
            // already looking, instead of dropping it on the floor.
            let _ = app.emit_to(
                CHAT_WINDOW_LABEL,
                CHAT_STREAM_EVENT,
                &ChatStreamEvent::Error {
                    text: e.to_string(),
                },
            );
            return;
        }

        let mut emit = emit;
        if let Err(e) =
            client.stream_reply(&text, image_path.as_deref(), DEFAULT_MAX_TOKENS, &mut emit)
        {
            emit(ChatStreamEvent::Error {
                text: e.to_string(),
            });
        }
    });

    Ok(())
}

/// Stops the in-flight turn. Safe to call when nothing is running.
#[tauri::command]
#[specta::specta]
pub fn chat_cancel(app: AppHandle) -> Result<(), String> {
    let client = app
        .try_state::<Arc<HttpChatClient>>()
        .ok_or_else(|| "Reply client is not available".to_string())?;
    client.cancel();
    Ok(())
}
