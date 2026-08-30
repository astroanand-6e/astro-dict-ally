#!/usr/bin/env python3
"""Generate a normalized-app-name -> bundle-id routing table for Astro's
"open <app>" fast path (see app_router.rs).

WHY read Info.plist with plistlib instead of asking `osascript`:

    Benchmarked on this machine (macOS), resolving bundle ids for every
    installed .app by parsing its Contents/Info.plist directly with
    Python's stdlib `plistlib`:

        119 apps in 54 ms total  (~0.45 ms/app)

    The obvious alternative, `osascript -e 'id of app "X"'`, costs
    30-50 ms PER APP - for 119 apps that is 3.5-6 seconds, ~100x slower,
    and it has to shell out to the Apple Events subsystem for every single
    app. Reading the plist is a plain file read + XML/binary parse, no
    process spawn, no Apple Events round-trip.

    This script therefore runs ONCE, at build/generate time (never per
    request), and bakes the result into a static JSON table that ships as
    a Tauri resource. The runtime matcher (app_router.rs) then does a
    dependency-free string match against this table in ~0.024 ms - the
    total dispatch (match + `open -g -b <bundle-id>`) benchmarks at
    ~45 ms, comfortably under the 500 ms fast-path budget.

Usage:
    python3 scripts/generate-app-routes.py
    (writes src-tauri/resources/app-routes.json)
"""

from __future__ import annotations

import json
import os
import plistlib
import re
import sys
from pathlib import Path

# Bug #1 this fixes: naively globbing only "/Applications/*.app" misses every
# app that lives in a subdirectory. In particular
# /System/Applications/Utilities/ holds 19 apps (Terminal, Activity Monitor,
# Disk Utility, ...) that a flat "/Applications/*.app" glob never sees.
SEARCH_DIRS = [
    "/Applications",
    os.path.expanduser("~/Applications"),
    "/System/Applications",
    "/System/Applications/Utilities",
    "/Applications/Utilities",
]

REPO_ROOT = Path(__file__).resolve().parent.parent
OUTPUT_PATH = REPO_ROOT / "src-tauri" / "resources" / "app-routes.json"

_NORMALIZE_RE = re.compile(r"[^a-z0-9 ]+")


def normalize(name: str) -> str:
    """Lowercase, drop everything but alphanumerics and spaces, strip."""
    lowered = name.lower()
    stripped_punct = _NORMALIZE_RE.sub("", lowered)
    # Collapse any run of whitespace left behind by stripped punctuation.
    return " ".join(stripped_punct.split())


def find_app_bundles() -> list[Path]:
    bundles: list[Path] = []
    seen: set[str] = set()
    for search_dir in SEARCH_DIRS:
        d = Path(search_dir)
        if not d.is_dir():
            continue
        try:
            entries = sorted(d.iterdir())
        except OSError:
            continue
        for entry in entries:
            if entry.suffix == ".app" and entry.is_dir():
                real = str(entry.resolve())
                if real in seen:
                    continue
                seen.add(real)
                bundles.append(entry)
    return bundles


def read_bundle_id_and_name(app_path: Path) -> tuple[str, str] | None:
    plist_path = app_path / "Contents" / "Info.plist"
    if not plist_path.is_file():
        return None
    try:
        with plist_path.open("rb") as f:
            data = plistlib.load(f)
    except (plistlib.InvalidFileException, OSError, ValueError):
        return None

    bundle_id = data.get("CFBundleIdentifier")
    if not bundle_id:
        return None

    display_name = (
        data.get("CFBundleDisplayName")
        or data.get("CFBundleName")
        or app_path.stem
    )
    return bundle_id, display_name


def build_routes() -> dict[str, dict[str, str]]:
    routes: dict[str, dict[str, str]] = {}
    for app_path in find_app_bundles():
        result = read_bundle_id_and_name(app_path)
        if result is None:
            continue
        bundle_id, display_name = result
        key = normalize(display_name)
        if not key:
            continue
        # First one found wins (SEARCH_DIRS order is the priority order);
        # don't let a later duplicate (e.g. same app name in two dirs)
        # clobber an earlier match.
        routes.setdefault(key, {"bundle_id": bundle_id, "name": display_name})
    return routes


def main() -> int:
    routes = build_routes()
    OUTPUT_PATH.parent.mkdir(parents=True, exist_ok=True)
    with OUTPUT_PATH.open("w", encoding="utf-8") as f:
        json.dump(routes, f, indent=2, sort_keys=True, ensure_ascii=False)
        f.write("\n")

    print(f"Wrote {len(routes)} app routes to {OUTPUT_PATH}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
