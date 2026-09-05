//! `src/managers/cua_agent/mcp_client.rs` — one JSON-RPC 2.0 round trip over
//! `cua-driver`'s stdio transport, per `docs/AGENT-LOOP.md` §1 and confirmed
//! by `docs/MCP-SURFACE.md` §1: **newline-delimited JSON-RPC 2.0, no
//! `Content-Length:` framing** (the binary links the upstream
//! `modelcontextprotocol/swift-sdk`'s `MCP.StdioTransport` verbatim).
//!
//! `McpClient::spawn` is generic over the transport halves
//! (`AsyncWrite`/`AsyncRead`) rather than hard-coded to
//! `tokio::process::{ChildStdin, ChildStdout}` for exactly one reason: this
//! task's boundaries forbid ever invoking the real `cua-driver` binary (it is
//! not even present on this machine), so every test below drives the client
//! over an in-memory `tokio::io::duplex` pipe standing in for a mock MCP
//! server. Production call sites (`CuaAgentManager`, once wired) pass the
//! real `ChildStdin`/`ChildStdout` from `CuaDriverClient::take_stdio()` — both
//! implement the same traits, so nothing about the client changes for real
//! use.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::task::JoinHandle;

/// A wedged `cua-driver` (hung, deadlocked, or simply never answering a
/// given request) must not be able to hang the rest of Astro — every request
/// this client sends races against this timeout. Not measured against a
/// live binary (none exists on this machine); chosen as a generous default
/// for a tool call that may involve the OS actually performing a click.
pub const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// The MCP protocol version this client speaks in its `initialize` request.
/// Astro is a pure tool caller — no sampling/roots capabilities of its own.
const MCP_PROTOCOL_VERSION: &str = "2024-11-05";

#[derive(Debug, Clone, PartialEq)]
pub struct McpError {
    pub code: i64,
    pub message: String,
    pub data: Option<Value>,
}

impl McpError {
    fn transport(message: impl Into<String>) -> Self {
        // -32000 is the JSON-RPC "server error" range's low end; there is no
        // more specific reserved code for "our own transport broke", so this
        // borrows that range rather than inventing an unreserved one.
        Self {
            code: -32000,
            message: message.into(),
            data: None,
        }
    }

    fn protocol(message: impl Into<String>) -> Self {
        Self {
            code: -32001,
            message: message.into(),
            data: None,
        }
    }
}

impl std::fmt::Display for McpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MCP error {}: {}", self.code, self.message)
    }
}

impl std::error::Error for McpError {}

/// The server's `initialize` response — kept for logging, not otherwise
/// consulted by the turn loop.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerInfo {
    pub name: String,
    pub version: String,
    pub capabilities: Value,
}

/// One tool as `tools/list` returns it, verbatim. `input_schema` is passed
/// through opaquely — see `docs/MCP-SURFACE.md` §2 on why its exact
/// `type`/`required` shape is not assumed here.
#[derive(Debug, Clone, PartialEq)]
pub struct McpToolSchema {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub enum McpContentBlock {
    Text(String),
    Image {
        data: String,
        mime_type: String,
    },
    /// Anything MCP's content-block union defines that this client doesn't
    /// specifically model yet — kept rather than dropped, so a transcript
    /// (`transcript.rs`) can still record it faithfully.
    Other(Value),
}

#[derive(Debug, Clone, PartialEq)]
pub struct McpToolResult {
    pub content: Vec<McpContentBlock>,
    pub is_error: bool,
}

/// A server → client message with no `id` — `notifications/progress`,
/// `notifications/message` (server-side logging), or anything else the
/// spec's notification namespace defines that this client doesn't parse
/// specifically.
#[derive(Debug, Clone, PartialEq)]
pub struct McpNotification {
    pub method: String,
    pub params: Value,
}

type PendingMap = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, McpError>>>>>;

/// Constructed once per `take_stdio()` call — `docs/AGENT-LOOP.md` §0
/// explains why there can only be one: a stdio pipe is process-private, and
/// `take_stdio()` can only succeed once per spawned `cua-driver` child.
pub struct McpClient {
    next_id: AtomicU64,
    to_writer: mpsc::UnboundedSender<String>,
    pending: PendingMap,
    notifications: broadcast::Sender<McpNotification>,
    timeout: Duration,
    // Aborted on Drop (see the `Drop` impl below) — a `JoinHandle` does *not*
    // stop its task just by being dropped, so this needs to be explicit.
    reader_task: JoinHandle<()>,
    writer_task: JoinHandle<()>,
}

impl McpClient {
    /// Spawns the reader/writer tasks against `stdin`/`stdout` and returns
    /// immediately. Does not perform the MCP handshake — call
    /// [`Self::initialize`] next. Uses [`DEFAULT_REQUEST_TIMEOUT`]; see
    /// [`Self::spawn_with_timeout`] for tests that want a short one.
    pub fn spawn<W, R>(stdin: W, stdout: R) -> Self
    where
        W: AsyncWrite + Unpin + Send + 'static,
        R: AsyncRead + Unpin + Send + 'static,
    {
        Self::spawn_with_timeout(stdin, stdout, DEFAULT_REQUEST_TIMEOUT)
    }

    pub fn spawn_with_timeout<W, R>(stdin: W, stdout: R, timeout: Duration) -> Self
    where
        W: AsyncWrite + Unpin + Send + 'static,
        R: AsyncRead + Unpin + Send + 'static,
    {
        let (to_writer_tx, mut to_writer_rx) = mpsc::unbounded_channel::<String>();
        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
        let (notif_tx, _) = broadcast::channel(64);

        // Writer task: one line per JSON-RPC request/notification, flushed
        // after every write — a piped child reading line-buffered stdin can
        // stall otherwise (`docs/AGENT-LOOP.md` §1).
        let writer_task = tokio::spawn(async move {
            let mut stdin = stdin;
            while let Some(line) = to_writer_rx.recv().await {
                if stdin.write_all(line.as_bytes()).await.is_err() {
                    break;
                }
                if stdin.write_all(b"\n").await.is_err() {
                    break;
                }
                if stdin.flush().await.is_err() {
                    break;
                }
            }
        });

        // Reader task: parse each line as a `Value`, route by whether `id`
        // is present (a response → the pending map's stashed `oneshot`) or
        // absent (a notification → the broadcast channel).
        let reader_pending = pending.clone();
        let reader_notif_tx = notif_tx.clone();
        let reader_task = tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            loop {
                match lines.next_line().await {
                    Ok(Some(line)) => {
                        if line.trim().is_empty() {
                            continue;
                        }
                        route_incoming_line(&line, &reader_pending, &reader_notif_tx);
                    }
                    _ => break, // EOF or a read error — either way, stop.
                }
            }
            // The child's stdout closed (it exited, or the pipe broke).
            // Fail every request still waiting rather than leaving its
            // `oneshot` to hang forever.
            let mut guard = reader_pending.lock().unwrap();
            for (_, tx) in guard.drain() {
                let _ = tx.send(Err(McpError::transport(
                    "cua-driver's stdout closed while a request was in flight",
                )));
            }
        });

        Self {
            next_id: AtomicU64::new(1),
            to_writer: to_writer_tx,
            pending,
            notifications: notif_tx,
            timeout,
            reader_task,
            writer_task,
        }
    }

    /// Subscribes to server-initiated notifications (no `id`). Each call
    /// gets an independent receiver; missed notifications from before a
    /// given `subscribe()` call are not replayed (a `broadcast` channel, not
    /// a log).
    pub fn subscribe_notifications(&self) -> broadcast::Receiver<McpNotification> {
        self.notifications.subscribe()
    }

    fn next_request_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::SeqCst)
    }

    async fn send_line(&self, payload: Value) -> Result<(), McpError> {
        let line = serde_json::to_string(&payload)
            .map_err(|e| McpError::transport(format!("failed to serialize request: {e}")))?;
        self.to_writer
            .send(line)
            .map_err(|_| McpError::transport("writer task is gone (cua-driver's stdin closed?)"))
    }

    /// One JSON-RPC request, correlated by id, racing the client's timeout.
    async fn request(&self, method: &str, params: Value) -> Result<Value, McpError> {
        let id = self.next_request_id();
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap().insert(id, tx);

        if let Err(e) = self
            .send_line(json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": method,
                "params": params,
            }))
            .await
        {
            self.pending.lock().unwrap().remove(&id);
            return Err(e);
        }

        match tokio::time::timeout(self.timeout, rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => {
                self.pending.lock().unwrap().remove(&id);
                Err(McpError::transport(
                    "response channel dropped before an answer arrived",
                ))
            }
            Err(_) => {
                self.pending.lock().unwrap().remove(&id);
                Err(McpError::transport(format!(
                    "request '{method}' (id {id}) timed out after {:?} — cua-driver may be wedged",
                    self.timeout
                )))
            }
        }
    }

    /// A JSON-RPC notification — no `id`, no response expected.
    async fn notify(&self, method: &str, params: Value) -> Result<(), McpError> {
        self.send_line(json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        }))
        .await
    }

    /// MCP handshake: `initialize` then the required `notifications/initialized`.
    pub async fn initialize(&self) -> Result<ServerInfo, McpError> {
        let result = self
            .request(
                "initialize",
                json!({
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "clientInfo": {
                        "name": "astro",
                        "version": env!("CARGO_PKG_VERSION"),
                    },
                    "capabilities": {},
                }),
            )
            .await?;

        self.notify("notifications/initialized", json!({})).await?;

        let server_info = result.get("serverInfo");
        Ok(ServerInfo {
            name: server_info
                .and_then(|s| s.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_string(),
            version: server_info
                .and_then(|s| s.get("version"))
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_string(),
            capabilities: result.get("capabilities").cloned().unwrap_or(json!({})),
        })
    }

    /// `tools/list` — fetched once, then filtered by
    /// `policy::filter_exposed_tools` before ever reaching an
    /// `InferenceEngine` (`docs/AGENT-LOOP.md` §1).
    pub async fn list_tools(&self) -> Result<Vec<McpToolSchema>, McpError> {
        let result = self.request("tools/list", json!({})).await?;
        let tools = result
            .get("tools")
            .and_then(Value::as_array)
            .ok_or_else(|| McpError::protocol("tools/list response missing a 'tools' array"))?;

        tools
            .iter()
            .map(|t| {
                let name = t
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or_else(|| McpError::protocol("a tool in tools/list is missing 'name'"))?
                    .to_string();
                let description = t
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let input_schema = t.get("inputSchema").cloned().unwrap_or(json!({}));
                Ok(McpToolSchema {
                    name,
                    description,
                    input_schema,
                })
            })
            .collect()
    }

    /// `tools/call` with `{name, arguments}`. Does not itself validate
    /// `arguments` against the schema or any safety policy — that happens
    /// in `policy::validate_before_call` *before* this is ever invoked
    /// (`docs/AGENT-LOOP.md` §1). This method's only job is to speak the
    /// protocol faithfully.
    pub async fn call_tool(&self, name: &str, arguments: Value) -> Result<McpToolResult, McpError> {
        let result = self
            .request(
                "tools/call",
                json!({
                    "name": name,
                    "arguments": arguments,
                }),
            )
            .await?;

        let is_error = result
            .get("isError")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let content = result
            .get("content")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(parse_content_block)
            .collect();

        Ok(McpToolResult { content, is_error })
    }
}

impl Drop for McpClient {
    fn drop(&mut self) {
        self.reader_task.abort();
        self.writer_task.abort();
    }
}

fn parse_content_block(v: Value) -> McpContentBlock {
    match v.get("type").and_then(Value::as_str) {
        Some("text") => McpContentBlock::Text(
            v.get("text")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        ),
        Some("image") => McpContentBlock::Image {
            data: v
                .get("data")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            mime_type: v
                .get("mimeType")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        },
        _ => McpContentBlock::Other(v),
    }
}

fn route_incoming_line(
    line: &str,
    pending: &PendingMap,
    notifications: &broadcast::Sender<McpNotification>,
) {
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        log::warn!("cua-driver sent a line that is not valid JSON: {line:?}");
        return;
    };

    match value.get("id").and_then(Value::as_u64) {
        Some(id) => {
            let sender = pending.lock().unwrap().remove(&id);
            let Some(sender) = sender else {
                log::warn!("cua-driver responded to unknown request id {id}");
                return;
            };
            let result = if let Some(err) = value.get("error") {
                Err(McpError {
                    code: err.get("code").and_then(Value::as_i64).unwrap_or(-32000),
                    message: err
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown error")
                        .to_string(),
                    data: err.get("data").cloned(),
                })
            } else {
                Ok(value.get("result").cloned().unwrap_or(json!(null)))
            };
            let _ = sender.send(result);
        }
        None => {
            if let Some(method) = value.get("method").and_then(Value::as_str) {
                let _ = notifications.send(McpNotification {
                    method: method.to_string(),
                    params: value.get("params").cloned().unwrap_or(json!({})),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::DuplexStream;

    /// A mock MCP server: reads newline-delimited JSON-RPC requests off
    /// `server_reads_client_writes` and answers them from a caller-supplied
    /// closure, writing responses to `server_writes_client_reads`. Stands in
    /// for `cua-driver mcp` — this task's boundaries forbid ever invoking
    /// the real binary (not present on this machine either).
    fn spawn_mock_server(
        server_reads_client_writes: DuplexStream,
        server_writes_client_reads: DuplexStream,
        mut respond: impl FnMut(&Value) -> Option<Value> + Send + 'static,
    ) -> JoinHandle<()> {
        tokio::spawn(async move {
            let mut lines = BufReader::new(server_reads_client_writes).lines();
            let mut out = server_writes_client_reads;
            while let Ok(Some(line)) = lines.next_line().await {
                if line.trim().is_empty() {
                    continue;
                }
                let Ok(req) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                if let Some(response) = respond(&req) {
                    let text = serde_json::to_string(&response).unwrap();
                    if out.write_all(text.as_bytes()).await.is_err() {
                        break;
                    }
                    if out.write_all(b"\n").await.is_err() {
                        break;
                    }
                    let _ = out.flush().await;
                }
            }
        })
    }

    /// Builds a connected client + mock-server pair. Returns the client and
    /// the server task handle (kept so the test can outlive it, though tests
    /// mostly just let it run until the test ends).
    fn client_with_mock_server(
        respond: impl FnMut(&Value) -> Option<Value> + Send + 'static,
    ) -> (McpClient, JoinHandle<()>) {
        // Two independent duplex pipes: one carries client→server bytes, the
        // other server→client — `McpClient::spawn` wants one `AsyncWrite`
        // half and one `AsyncRead` half, and a `DuplexStream` implements
        // both, so only one direction of each pair is ever actually used.
        let (client_writes, server_reads) = tokio::io::duplex(64 * 1024);
        let (server_writes, client_reads) = tokio::io::duplex(64 * 1024);
        let server = spawn_mock_server(server_reads, server_writes, respond);
        let client =
            McpClient::spawn_with_timeout(client_writes, client_reads, Duration::from_millis(500));
        (client, server)
    }

    fn canned_initialize_response(req: &Value) -> Option<Value> {
        if req.get("method") == Some(&json!("initialize")) {
            Some(json!({
                "jsonrpc": "2.0",
                "id": req["id"],
                "result": {
                    "serverInfo": {"name": "mock-cua-driver", "version": "0.0.0-test"},
                    "capabilities": {},
                },
            }))
        } else {
            None // `notifications/initialized` has no id and expects no reply
        }
    }

    #[tokio::test]
    async fn initialize_round_trips_server_info() {
        let (client, _server) = client_with_mock_server(canned_initialize_response);
        let info = client
            .initialize()
            .await
            .expect("initialize should succeed");
        assert_eq!(info.name, "mock-cua-driver");
        assert_eq!(info.version, "0.0.0-test");
    }

    #[tokio::test]
    async fn list_tools_parses_names_and_schemas() {
        let (client, _server) = client_with_mock_server(|req| match req["method"].as_str() {
            Some("initialize") => canned_initialize_response(req),
            Some("tools/list") => Some(json!({
                "jsonrpc": "2.0",
                "id": req["id"],
                "result": {
                    "tools": [
                        {"name": "click", "description": "click an element", "inputSchema": {"type": "object"}},
                        {"name": "drag", "description": "drag", "inputSchema": {"type": "object"}},
                    ]
                },
            })),
            _ => None,
        });
        client.initialize().await.unwrap();
        let tools = client
            .list_tools()
            .await
            .expect("tools/list should succeed");
        assert_eq!(tools.len(), 2);
        assert_eq!(tools[0].name, "click");
        assert_eq!(tools[1].name, "drag");
    }

    #[tokio::test]
    async fn call_tool_reports_server_side_error_as_err_result() {
        let (client, _server) = client_with_mock_server(|req| match req["method"].as_str() {
            Some("tools/call") => Some(json!({
                "jsonrpc": "2.0",
                "id": req["id"],
                "result": {
                    "isError": true,
                    "content": [{"type": "text", "text": "element_index 7 not found"}],
                },
            })),
            _ => None,
        });
        let result = client
            .call_tool(
                "click",
                json!({"pid": 1, "window_id": 1, "element_index": 7}),
            )
            .await
            .expect("transport-level call should still succeed");
        assert!(result.is_error);
        assert_eq!(
            result.content,
            vec![McpContentBlock::Text("element_index 7 not found".into())]
        );
    }

    #[tokio::test]
    async fn a_request_the_server_never_answers_times_out_instead_of_hanging() {
        // The mock server answers nothing at all — simulates a wedged
        // `cua-driver` per `docs/AGENT-LOOP.md`'s "a timeout so a wedged
        // child cannot hang the app" requirement.
        let (client, _server) = client_with_mock_server(|_req| None);
        let result = client.list_tools().await;
        assert!(result.is_err());
        assert!(result.unwrap_err().message.contains("timed out"));
    }

    #[tokio::test]
    async fn the_server_closing_its_stdout_fails_pending_requests_instead_of_hanging() {
        // Drop the server side of the response pipe immediately, without
        // answering — simulates `cua-driver` exiting mid-request.
        let (client_writes, server_reads) = tokio::io::duplex(64 * 1024);
        let (server_writes, client_reads) = tokio::io::duplex(64 * 1024);
        drop(server_reads); // nobody reads the client's requests
        drop(server_writes); // the client's read half sees EOF immediately
        let client =
            McpClient::spawn_with_timeout(client_writes, client_reads, Duration::from_secs(5));
        let result = client.list_tools().await;
        assert!(result.is_err());
        assert!(result.unwrap_err().message.contains("stdout closed"));
    }
}
