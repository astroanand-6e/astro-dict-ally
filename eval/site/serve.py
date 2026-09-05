#!/usr/bin/env python3
"""Serve the results site locally, with inline audio playback.

    python3 eval/site/serve.py

Binds 127.0.0.1 only. Serves `eval/site/` as the document root, plus one extra
read-only mapping:

    /audio/<name>.wav  ->  ~/Library/Application Support/com.anand.astro/recordings/<name>.wav

This exists so the browser can play a clip inline without any WAV being copied
into the repo. The mapping is GET-only, restricted to `.wav` files whose resolved
path is inside the recordings directory, and the recordings directory is opened
read-only. Nothing is written anywhere and nothing leaves this machine.

Opening `eval/site/index.html` directly with `open` also works, but browsers
normally refuse to read a WAV that lives outside the page's own folder, so the
inline player will be silent and you get an `afplay` line to paste instead. This
server is the version where the audio just plays.

This server also adds three read-only, loopback-only endpoints for the live
dashboard:

    GET /events              SSE stream, one "update" event per change, with
                              a {"results": N, "harness": M} version pair the
                              page uses to know which panel to refetch.
    GET /api/data             the same dict build.py writes into data.js,
                              computed fresh (build.build_data() in-process,
                              nothing written to disk).
    GET /api/harness/runs     one row per eval/results/harness/*.meta.json.
    GET /api/harness/run/<id> {"meta": ..., "steps": [...]} for one run,
                              tailing its .jsonl.

A background thread polls eval/results/ (mtime + size, stdlib only, no
watchdog dependency) about every 1.5s. Nothing under eval/results/harness/
is ever written by this server — that directory is T-073's, read-only here.
If `/events` is unreachable (opened via `open eval/site/index.html`, or an
older server), the page falls back to its static `data.js` snapshot.
"""

import argparse
import http.server
import json
import os
import posixpath
import socketserver
import sys
import threading
import time
import urllib.parse
import webbrowser

HERE = os.path.dirname(os.path.abspath(__file__))
EVAL = os.path.dirname(HERE)
RESULTS = os.path.join(EVAL, "results")
HARNESS_DIR = os.path.join(RESULTS, "harness")
RECORDINGS = os.path.realpath(os.path.expanduser(
    "~/Library/Application Support/com.anand.astro/recordings"
))

sys.path.insert(0, HERE)
import build  # noqa: E402 — reused for /api/data, never for writing anything

# ---------------------------------------------------------------------------
# live-update watcher: stdlib polling only (mtime + size), no filesystem
# events dependency. Watches eval/results/ (ASR raw/summary + any future
# publish) and eval/results/harness/ (T-073's live run transcripts)
# separately, so the SSE stream can tell a reader which panel to refresh
# without re-sending the whole dashboard on every tick.

_watch_lock = threading.Lock()
_watch_state = {"results": 0, "harness": 0, "results_sig": {}, "harness_sig": {}}


def _snapshot(root):
    sig = {}
    if not os.path.isdir(root):
        return sig
    for dirpath, _dirnames, filenames in os.walk(root):
        for fn in filenames:
            p = os.path.join(dirpath, fn)
            try:
                st = os.stat(p)
            except OSError:
                continue
            sig[p] = (st.st_mtime_ns, st.st_size)
    return sig


def _poll_loop():
    while True:
        full = _snapshot(RESULTS)
        harness_prefix = HARNESS_DIR + os.sep
        harness_sig = {p: v for p, v in full.items() if p.startswith(harness_prefix)}
        results_sig = {p: v for p, v in full.items() if p not in harness_sig}
        with _watch_lock:
            if results_sig != _watch_state["results_sig"]:
                _watch_state["results_sig"] = results_sig
                _watch_state["results"] += 1
            if harness_sig != _watch_state["harness_sig"]:
                _watch_state["harness_sig"] = harness_sig
                _watch_state["harness"] += 1
        time.sleep(1.5)


def _watch_version():
    with _watch_lock:
        return {"results": _watch_state["results"], "harness": _watch_state["harness"]}


class Handler(http.server.SimpleHTTPRequestHandler):
    def __init__(self, *a, **kw):
        super().__init__(*a, directory=HERE, **kw)

    def translate_path(self, path):
        clean = urllib.parse.urlparse(path).path
        if clean.startswith("/audio/"):
            name = posixpath.basename(urllib.parse.unquote(clean))
            if name.endswith(".wav"):
                candidate = os.path.realpath(os.path.join(RECORDINGS, name))
                # containment check: never serve outside the recordings dir
                if candidate.startswith(RECORDINGS + os.sep):
                    return candidate
            return os.path.join(HERE, "__no_such_file__")
        return super().translate_path(path)

    def end_headers(self):
        # connect-src 'self' (not 'none'): the live panels fetch /api/* and
        # subscribe to /events on this same loopback origin. That is not
        # phoning home — it is the page talking to the process that served
        # it. No third-party origin is ever in this policy.
        self.send_header("Content-Security-Policy",
                         "default-src 'self'; script-src 'self'; "
                         "style-src 'self' 'unsafe-inline'; media-src 'self'; "
                         "img-src 'self' data:; connect-src 'self'; "
                         "form-action 'none'; base-uri 'none'")
        self.send_header("Referrer-Policy", "no-referrer")
        super().end_headers()

    def log_message(self, fmt, *args):
        if "--verbose" in sys.argv:
            super().log_message(fmt, *args)

    # ----------------------------------------------------------- live API

    def do_GET(self):
        parsed = urllib.parse.urlparse(self.path)
        if parsed.path == "/events":
            return self._sse()
        if parsed.path == "/api/data":
            return self._json(build.build_data())
        if parsed.path == "/api/harness/runs":
            return self._json(self._harness_runs())
        if parsed.path.startswith("/api/harness/run/"):
            run_id = posixpath.basename(
                urllib.parse.unquote(parsed.path[len("/api/harness/run/"):]))
            return self._harness_run(run_id)
        return super().do_GET()

    def _json(self, obj, status=200):
        body = json.dumps(obj, ensure_ascii=False).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        try:
            self.wfile.write(body)
        except (BrokenPipeError, ConnectionResetError):
            pass

    def _sse(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Cache-Control", "no-cache")
        self.send_header("X-Accel-Buffering", "no")
        self.end_headers()
        last = None
        try:
            while True:
                v = _watch_version()
                if v != last:
                    last = v
                    msg = "event: update\ndata: %s\n\n" % json.dumps(v)
                else:
                    msg = ": keep-alive\n\n"
                self.wfile.write(msg.encode("utf-8"))
                self.wfile.flush()
                time.sleep(1.0)
        except (BrokenPipeError, ConnectionResetError):
            pass

    def _harness_runs(self):
        if not os.path.isdir(HARNESS_DIR):
            return []
        runs = []
        for fn in os.listdir(HARNESS_DIR):
            if not fn.endswith(".meta.json"):
                continue
            run_id = fn[: -len(".meta.json")]
            meta = self._read_json(os.path.join(HARNESS_DIR, fn))
            if meta is None:
                continue
            meta.setdefault("run_id", run_id)
            runs.append(meta)
        runs.sort(key=lambda m: m.get("started_at") or "", reverse=True)
        return runs

    def _harness_run(self, run_id):
        # run_id already basename()'d by the caller — no path traversal.
        meta_path = os.path.join(HARNESS_DIR, run_id + ".meta.json")
        jsonl_path = os.path.join(HARNESS_DIR, run_id + ".jsonl")
        meta = self._read_json(meta_path)
        if meta is None:
            return self._json({"error": "no such run"}, status=404)
        steps = []
        try:
            with open(jsonl_path, encoding="utf-8") as fh:
                for line in fh:
                    line = line.strip()
                    if not line:
                        continue
                    try:
                        steps.append(json.loads(line))
                    except ValueError:
                        # a line mid-flush from a concurrent writer — skip it,
                        # it will be complete on the next poll.
                        continue
        except OSError:
            pass
        return self._json({"meta": meta, "steps": steps})

    @staticmethod
    def _read_json(path):
        try:
            with open(path, encoding="utf-8") as fh:
                return json.load(fh)
        except (OSError, ValueError):
            return None


def main():
    ap = argparse.ArgumentParser(description="Serve the code-switch results site.")
    ap.add_argument("--port", type=int, default=8731)
    ap.add_argument("--no-open", action="store_true", help="don't open a browser")
    ap.add_argument("--verbose", action="store_true", help="log every request")
    args = ap.parse_args()

    if not os.path.exists(os.path.join(HERE, "index.html")):
        print("error: eval/site/index.html missing — run: python3 eval/site/build.py",
              file=sys.stderr)
        return 1
    if not os.path.isdir(RECORDINGS):
        print("warning: recordings dir not found, inline audio will 404:\n  %s"
              % RECORDINGS, file=sys.stderr)

    # ThreadingTCPServer, not TCPServer: an open /events SSE connection must
    # not block ordinary page/audio requests. Still 127.0.0.1-only.
    class Server(socketserver.ThreadingTCPServer):
        allow_reuse_address = True
        daemon_threads = True

    port = args.port
    for attempt in range(20):
        try:
            httpd = Server(("127.0.0.1", port), Handler)
            break
        except OSError:
            port += 1
    else:
        print("error: no free port near %d" % args.port, file=sys.stderr)
        return 1

    threading.Thread(target=_poll_loop, daemon=True).start()

    url = "http://127.0.0.1:%d/" % port
    print("code-switch benchmark  ->  %s" % url)
    print("audio  ->  %s  (read-only, never copied)" % RECORDINGS)
    print("live updates  ->  /events (SSE), watching %s" % RESULTS)
    print("ctrl-c to stop")
    if not args.no_open:
        webbrowser.open(url)
    try:
        httpd.serve_forever()
    except KeyboardInterrupt:
        print("\nstopped")
    return 0


if __name__ == "__main__":
    sys.exit(main())
