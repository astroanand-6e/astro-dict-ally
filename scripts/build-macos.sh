#!/usr/bin/env bash
#
# Build Astro on macOS with a stable code signature.
#
# Why this script exists: `tauri.conf.json` deliberately does NOT pin a
# `signingIdentity` — pinning one developer's certificate is what broke a
# teammate's build (commit 0bc6061 removed it). But the alternative Tauri falls
# back to is *ad-hoc* signing, and an ad-hoc signature has a different
# cdhash on every build, so macOS treats each rebuild as a different app and
# silently drops the Accessibility and Microphone grants — the global hotkey
# just stops working until you re-grant them in System Settings.
#
# So: resolve *this machine's* signing identity from the keychain at build
# time and export it. No certificate lives in the repo, and TCC grants survive
# rebuilds because the signature is stable per developer.
#
# Usage:
#   ./scripts/build-macos.sh            # release bundle (default)
#   ./scripts/build-macos.sh --debug    # pass any extra args through to tauri
#
# Override the auto-detection by exporting APPLE_SIGNING_IDENTITY yourself
# (required if you hold more than one codesigning identity, e.g. in CI).

set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "build-macos.sh is macOS-only; use 'bun run tauri build' elsewhere." >&2
  exit 1
fi

if [[ -z "${APPLE_SIGNING_IDENTITY:-}" ]]; then
  # `security find-identity -v -p codesigning` prints lines like:
  #   1) <SHA1> "Apple Development: you@example.com (TEAMID)"
  # (read -a rather than mapfile: macOS ships bash 3.2)
  identities=()
  while IFS= read -r line; do
    [[ -n "$line" ]] && identities+=("$line")
  done < <(
    security find-identity -v -p codesigning 2>/dev/null |
      sed -n 's/^ *[0-9]*) [0-9A-Fa-f]* "\(.*\)"$/\1/p'
  )

  case ${#identities[@]} in
    0)
      cat >&2 <<'MSG'
ERROR: no code-signing identity found in your keychain.

Building now would sign the app AD-HOC. That builds fine, but macOS will drop
Astro's Accessibility and Microphone permissions on every rebuild and the
global hotkey will stop working until you re-grant them.

Fix one of these ways:
  * Sign in to Xcode / developer.apple.com with an Apple ID and let it create a
    free "Apple Development" certificate, then re-run this script; or
  * Accept the consequence deliberately:
        APPLE_SIGNING_IDENTITY="-" ./scripts/build-macos.sh
    ("-" is codesign's ad-hoc identity.)
MSG
      exit 1
      ;;
    1)
      APPLE_SIGNING_IDENTITY="${identities[0]}"
      ;;
    *)
      echo "ERROR: ${#identities[@]} code-signing identities found:" >&2
      printf '  - %s\n' "${identities[@]}" >&2
      echo "Pick one and re-run, e.g.:" >&2
      echo "  export APPLE_SIGNING_IDENTITY=\"${identities[0]}\"" >&2
      exit 1
      ;;
  esac
fi

export APPLE_SIGNING_IDENTITY
echo "Signing identity: ${APPLE_SIGNING_IDENTITY}"

# Intel Macs have no prebuilt ONNX Runtime; link against the Homebrew copy.
if [[ "$(uname -m)" == "x86_64" && -z "${ORT_LIB_LOCATION:-}" ]] && command -v brew >/dev/null 2>&1; then
  if ort_prefix="$(brew --prefix onnxruntime 2>/dev/null)" && [[ -d "$ort_prefix/lib" ]]; then
    export ORT_LIB_LOCATION="$ort_prefix/lib"
    export ORT_PREFER_DYNAMIC_LINK=1
    echo "ORT_LIB_LOCATION: ${ORT_LIB_LOCATION}"
  fi
fi

exec bun run tauri build "$@"
