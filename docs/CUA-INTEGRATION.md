# CUA integration — end-to-end wiring (T-065)

This closes out `docs/AGENT-LOOP.md`'s addendum and `managers/cua_agent/mod.rs`'s
old "not yet wired into `lib.rs`" note. Every piece named below now exists and is
connected; this doc is the assembled data flow plus an explicit accounting of what
is *wired* versus what is *proven* — those are different claims, and conflating
them is exactly what the task that produced this doc was told not to do.

**No real `cua-driver` binary or TCC (Accessibility/Screen Recording) grant exists
on the machine this was built on.** Nothing here was invoked against the real
binary; per the standing project rule, `cua-driver --help` in particular was never
run (it ignores flags and launches for real). Every claim of "tested" below means
"passes under `cargo test --lib cua` with `HANDY_FORCE_AI_STUB=1`, against mocks."

## 1. The full chain, one request at a time

```
Frontend                Tauri commands              Managers
--------                --------------              --------
"do X" ─────────► cua_agent_start(goal) ─────► settings.cua_agent_enabled?
                                                  │ no  → Err, nothing touched
                                                  │ yes
                                                  ▼
                                          CuaDriverClient::ensure_running()
                                          (spawn_blocking; may prompt AX/Screen
                                           Recording — see docs/CUA-RUNTIME.md)
                                                  │
                                                  ▼
                                          HttpVlmClient::ensure_running()
                                          (spawn_blocking; spawns
                                           server/vlm/serve_http.py if
                                           vlm_http_autostart_command is set
                                           and nothing is answering the port)
                                                  │
                                                  ▼
                                  CuaAgentManager::start_run()
                                    ├─ mcp_client(): lazily takes cua-driver's
                                    │   stdio (CuaDriverClient::take_stdio,
                                    │   one-time-only per spawn) and spawns +
                                    │   initializes an McpClient
                                    ├─ builds LfmHttpEngine(vlm_client)
                                    ├─ builds TurnLoop::new(mcp, engine, ...)
                                    │     .with_confirmation_gate(self)
                                    └─ tauri::async_runtime::spawn(turn_loop.run(goal))
                                         returns run_id immediately
                                                  │
                              (async, on its own task, per docs/AGENT-LOOP.md §2)
                                                  ▼
                    loop { mcp.list_tools() → policy::filter_exposed_tools()
                           → engine.generate(messages, tools)   [LfmHttpEngine]
                             ├─ screen_capture::capture_screen_with_context()
                             ├─ vlm.describe_screen(png, prompt)   [HttpVlmClient]
                             ├─ tool_call_parser::parse_tool_calls(raw)
                             │    or implicit_click_from_bbox_response(...)
                             └─ element_resolution::resolve(label, ax_tree)
                           → policy.validate_before_call(call, state)
                             ├─ Ok            → mcp.call_tool()  [→ cua-driver]
                             ├─ Err(Destructive...) → CuaAgentManager (as
                             │      ConfirmationGate) emits
                             │      CuaAgentConfirmationRequired, awaits a
                             │      oneshot reply (120s timeout → deny)
                             └─ Err(other)     → folded back as a rejected
                                                  Tool message, never reaches
                                                  cua-driver
                    } until a StopReason
                                                  │
                                                  ▼
                            CuaAgentManager::finish_run() emits
                            CuaAgentRunFinished { run_id, status, detail }

Frontend (separately) ──► cua_agent_resolve_confirmation(run_id, call_id, approved)
                            → CuaAgentManager::resolve_confirmation()
                              (delivers to the pending oneshot sender, or is a
                               silent no-op if that call already timed out)

Frontend (separately) ──► cua_agent_abort() → CancellationToken::cancel()
                            (stops the *next* step; never interrupts a call
                             already in flight — docs/AGENT-LOOP.md §5)

Frontend (separately) ──► cua_agent_status() → { running, run_id, last_stop_reason }
                            (passive read, spawns/touches nothing)
```

## 2. Settings gates

Two independent knobs, both off by default, both must be true (or ensured
manually) for any of this to run real code that clicks the screen:

- `cua_driver_enabled` — whether `lib.rs` autostarts `cua-driver mcp` on launch.
  Pre-existing (T-046/T-050 era).
- `cua_agent_enabled` — whether `lib.rs` autostarts the VLM server on launch, and
  the single gate `cua_agent_start` checks before doing anything at all. New
  wiring this task landed: the setting field already existed
  (`settings.rs::cua_agent_enabled`, added ahead of this task but never read
  anywhere), and this task is what actually reads it.

These are deliberately independent — a user could run `cua-driver` standalone
(e.g. via Clicky) without ever turning on Astro's own agent loop, or vice versa
(unlikely to be useful, but nothing in this wiring forces them to move together).

`cua_agent_start` does not rely on either autostart block having already run
(e.g. right after flipping `cua_agent_enabled` on, before an app restart) — it
calls `ensure_running` on both clients itself before calling
`CuaAgentManager::start_run`, so a run started immediately after the setting
flip still works.

## 3. The confirmation-gate round trip

`docs/AGENT-LOOP.md` §4's "what I could not verify" flagged this shape (event
out + a separate command in, resolved by a oneshot) as unconfirmed against any
existing precedent in this codebase. It's now built (`CuaAgentConfirmationRequired`
event, `cua_agent_resolve_confirmation` command) — but it is **the first thing
in this codebase to use that shape**, and there is no frontend component yet
that listens for the event and calls the command back. The hard requirement
from the task brief — a destructive action must not proceed on a timeout or a
missing response — is enforced structurally in
`CuaAgentManager::request_confirmation`: the only way it returns `true` is an
explicit `Ok(Ok(true))` from the oneshot; a timeout, a dropped sender, or an
explicit `false` all fall through to the same `false` return. There is no code
path that defaults to permission.

## 4. What's tested vs. what's merely wired

**Tested (unit tests, against mocks, `cargo test --lib cua`, 80/80 passing):**

- Everything `docs/AGENT-LOOP.md`'s addendum already listed: MCP stdio framing,
  the `InferenceEngine`/turn-loop seam, both policy layers, the step/rejection
  caps, and the T-063 additions (`LfmHttpEngine`'s parse → resolve pipeline
  against fixture AX trees, the tool-call parser, the Rust element resolver).
- `CuaAgentManager::describe_stop_reason` (every `StopReason` variant maps to a
  status string without misrepresenting a rejection as success).
- `CuaAgentManager::resolve_confirmation`'s delivery mechanics (a pending
  oneshot sender receives exactly the value sent).
- The "no active run" branch of `ConfirmationGate::request_confirmation`
  returning `false` immediately.

**Wired, not proven — the seams this task could not exercise, because they
need a real `cua-driver` binary, a live VLM server, a real TCC grant, or a
running frontend:**

1. `CuaDriverClient::ensure_running` → `take_stdio` → `McpClient::spawn` →
   `initialize()` against a real `cua-driver mcp` child. This whole path is
   only ever driven by mock stdio pipes (`tokio::io::duplex`) in tests.
2. `HttpVlmClient::ensure_running` actually spawning
   `server/vlm/serve_http.py` and the server answering `/config`/`/describe`
   for real (a sibling worker owns `server/`; this task did not touch it).
3. `LfmHttpEngine::describe` — `capture_screen_with_context()` past its
   fixture route (`HANDY_SCREEN_CONTEXT_FIXTURE_PNG`), i.e. the native
   ScreenCaptureKit/AXUIElement path (T-059) actually producing a usable
   AX tree on a real window.
4. The full `TurnLoop::run` executing against a real `McpClient` talking to a
   real `cua-driver` — every turn-loop test drives it against `MockMcp`, never
   `McpClient` itself wired to a live process.
5. The confirmation-gate event/command round trip against an actual frontend.
   No React component in `src/` subscribes to `cua-agent-confirmation-required`
   or calls `cua_agent_resolve_confirmation`/`cua_agent_abort`/`cua_agent_start`
   yet — this task's scope was the Rust-side wiring and Tauri command surface,
   not a settings-page UI. A human clicking "approve" today has nothing to
   click; only the 120s timeout-deny path can currently fire in practice.
6. `TurnLoop`/`turn_loop.rs` does not call `transcript::TranscriptWriter` at
   all — the logging seam `docs/AGENT-LOOP.md` §6 specifies exists
   (`transcript.rs`, unit-tested on its own) but nothing threads it through a
   real run yet. A run today produces no on-disk JSONL trail; the only
   record of what happened is the `CuaAgentRunFinished` event's `status`/
   `detail` pair and Astro's ordinary log output.
7. Default tuning numbers (`max_steps: 20`, `max_consecutive_rejections: 2`,
   this task's own `CONFIRMATION_TIMEOUT: 120s`) are unmeasured guesses, not
   validated against a real task's actual step count or a real human's actual
   response latency.
8. Whether `cua-driver`'s actual `tools/list` schema and tool-call results
   match every shape `policy.rs`/`turn_loop.rs`'s best-effort state-folding
   assumes (`docs/AGENT-LOOP.md`'s own "what I could not verify" already
   flagged this; nothing in this task changes that).

## 5. What a follow-up task should do next, in rough priority order

1. Build the frontend piece: a listener for `cua-agent-confirmation-required`
   / `cua-agent-run-finished` and a minimal UI to start/abort a run and
   approve/deny a confirmation. Without this, item 5 above means the
   confirmation gate is exercised in practice only via its timeout-deny path.
2. Thread `transcript::TranscriptWriter` through `TurnLoop` (a signature
   change to `TurnLoop::new`/`run`, plus `CuaAgentManager` constructing one
   per run at `app_data_dir(app)?.join("cua_agent_runs").join(run_id)`,
   mirroring `history.rs`'s own use of that helper).
3. The first live round trip against a real `cua-driver` binary and a real
   VLM server, once both are available on a dev machine with the necessary
   TCC grants — this is the only way to close out items 1–4 in §4 above.
