"""T-073 — a local-model agent-loop harness, ported from the discipline
proven in `src-tauri/src/managers/cua_agent/` (`turn_loop.rs`, `policy.rs`,
`transcript.rs`, `engine.rs`): step cap, abort-after-N-consecutive-rejections,
structured JSONL transcript, an engine trait so the model is swappable, and
validate-before-call. This package re-derives those *semantics* in Python
against local VLM adapters (`server/vlm/registry.py`) rather than importing
Rust — see `docs/HARNESS.md`-equivalent module docstrings below for the
mapping from each Rust concept to its Python counterpart.

Fully on-device: every engine here only ever calls `server/vlm/*` adapters
(MLX, local weights) or `StubEngine` (no inference at all). Nothing in this
package makes a network request.
"""
