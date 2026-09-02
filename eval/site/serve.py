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
"""

import argparse
import http.server
import os
import posixpath
import socketserver
import sys
import urllib.parse
import webbrowser

HERE = os.path.dirname(os.path.abspath(__file__))
RECORDINGS = os.path.realpath(os.path.expanduser(
    "~/Library/Application Support/com.anand.astro/recordings"
))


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
        # connect-src 'none' is the point: this page must never phone home.
        # style-src allows inline because the charts size their bars with a
        # style attribute; that does not weaken the no-network guarantee.
        self.send_header("Content-Security-Policy",
                         "default-src 'self'; script-src 'self'; "
                         "style-src 'self' 'unsafe-inline'; media-src 'self'; "
                         "img-src 'self' data:; connect-src 'none'; "
                         "form-action 'none'; base-uri 'none'")
        self.send_header("Referrer-Policy", "no-referrer")
        super().end_headers()

    def log_message(self, fmt, *args):
        if "--verbose" in sys.argv:
            super().log_message(fmt, *args)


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

    socketserver.TCPServer.allow_reuse_address = True
    port = args.port
    for attempt in range(20):
        try:
            httpd = socketserver.TCPServer(("127.0.0.1", port), Handler)
            break
        except OSError:
            port += 1
    else:
        print("error: no free port near %d" % args.port, file=sys.stderr)
        return 1

    url = "http://127.0.0.1:%d/" % port
    print("code-switch benchmark  ->  %s" % url)
    print("audio  ->  %s  (read-only, never copied)" % RECORDINGS)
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
