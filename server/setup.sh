#!/usr/bin/env bash
# Creates the ASR server's virtualenv. Run once, from the repo root:
#   ./server/setup.sh
#
# A dedicated venv rather than your global Python on purpose: mlx-vlm pins
# transformers versions that tend to fight whatever else you have installed,
# and a broken global env is far more annoying to unpick than a throwaway one.
set -euo pipefail

cd "$(dirname "$0")"
REPO_ROOT="$(cd .. && pwd)"

if [[ "$(uname -s)" != "Darwin" || "$(uname -m)" != "arm64" ]]; then
    echo "error: the ASR server needs Apple Silicon — MLX has no CPU or Intel path." >&2
    exit 1
fi

PY="${PYTHON:-python3}"
"$PY" -c 'import sys; raise SystemExit(0 if sys.version_info >= (3, 10) else 1)' || {
    echo "error: Python 3.10+ required. Set PYTHON=/path/to/python3 to choose one." >&2
    exit 1
}

echo "==> creating venv in server/.venv"
"$PY" -m venv .venv
./.venv/bin/python -m pip install --quiet --upgrade pip
echo "==> installing dependencies (a few minutes; mlx and transformers are large)"
./.venv/bin/python -m pip install --quiet -r requirements.txt

# T-089: Kokoro TTS (server/tts/engines/kokoro_mlx.py) needs the espeak-ng
# system binary, not a Python package — misaki's English G2P falls back to
# it for out-of-dictionary words (e.g. "Kokoro" itself isn't in its built-in
# dictionary). Without it, synthesizing any text with an OOD word crashes;
# checked here rather than left to a confusing runtime TypeError later.
if ! command -v espeak-ng >/dev/null 2>&1; then
    echo "==> espeak-ng not found; installing via Homebrew (required for Kokoro TTS)"
    brew install espeak-ng
fi

echo
echo "done."
echo
echo "Pick 'Astro Code-Switch' as the model in Astro."
echo
echo "Running Astro from this checkout? Nothing else to do — it finds the"
echo "server itself. Running the installed Astro.app? It cannot know where"
echo "this checkout is, so set Settings > Models > Server directory to:"
echo "    $REPO_ROOT"
echo
echo "The first run downloads"
echo "~4.8 GB of weights from Hugging Face and caches them; later runs are instant."
