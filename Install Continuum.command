#!/bin/bash
# Continuum installer for macOS.
#
# Double-click this file in Finder (or run it in Terminal). It checks what
# Continuum needs to build, offers to install anything missing using each
# tool's official installer, builds Continuum from this folder, and copies
# Continuum.app into your Applications folder. It asks before installing
# anything and before replacing an existing copy of Continuum.
#
# Your projects and settings live in
# ~/Library/Application Support/dev.continuum.desktop and are never touched.
#
# Options (for testing): CONTINUUM_INSTALL_DIR=/some/folder installs there
# instead of /Applications; CONTINUUM_NO_OPEN=1 skips opening the app.

set -euo pipefail

REPO="$(cd "$(dirname "$0")" && pwd -P)"
DEST="${CONTINUUM_INSTALL_DIR:-/Applications}"
APP_NAME="Continuum.app"
BUNDLE="$REPO/apps/desktop/src-tauri/target/release/bundle/macos/$APP_NAME"

say()  { printf '\n\033[1m%s\033[0m\n' "$*"; }
info() { printf '  %s\n' "$*"; }
fail() { printf '\n\033[31mInstallation stopped:\033[0m %s\n' "$*"; pause_and_exit 1; }
pause_and_exit() {
  # Keep the Terminal window readable when the script was double-clicked.
  if [ -t 0 ]; then printf '\nPress Return to close this window.'; read -r _ || true; fi
  exit "${1:-0}"
}
ask() {
  # ask "Question?" -> returns 0 for yes. Defaults to no.
  local reply
  printf '\n%s [y/N] ' "$1"
  read -r reply || reply=""
  [[ "$reply" =~ ^[Yy]([Ee][Ss])?$ ]]
}
trap 'fail "a step failed (see the messages above)."' ERR

say "Continuum installer"
info "Source folder: $REPO"
info "Installing to: $DEST/$APP_NAME"

# --- Platform -------------------------------------------------------------
[ "$(uname -s)" = "Darwin" ] || fail "this installer is for macOS only."
ARCH="$(uname -m)"
info "This Mac: macOS $(sw_vers -productVersion), $ARCH"
if [ "$ARCH" != "arm64" ]; then
  info "Note: Continuum has only been tested on Apple Silicon. Building on $ARCH should work but is untested."
fi
[ -f "$REPO/apps/desktop/package.json" ] || fail "this file must stay in the root of the Continuum folder."

# Tools installed by rustup or Homebrew may not be on PATH in a fresh window.
export PATH="$HOME/.cargo/bin:/opt/homebrew/opt/rustup/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"

# --- Xcode Command Line Tools -----------------------------------------------
say "1/5  Xcode Command Line Tools"
if xcode-select -p >/dev/null 2>&1; then
  info "Found."
else
  info "Not installed. macOS will show its own installer window."
  xcode-select --install >/dev/null 2>&1 || true
  info "Finish that installation, then double-click this installer again."
  pause_and_exit 0
fi

# --- Rust -----------------------------------------------------------------
say "2/5  Rust"
if command -v cargo >/dev/null 2>&1; then
  info "Found: $(cargo --version)"
else
  info "Not installed. Continuum is built with Rust."
  if ask "Install Rust now with the official installer from rustup.rs?"; then
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
    # shellcheck disable=SC1091
    . "$HOME/.cargo/env"
    info "Installed: $(cargo --version)"
  else
    fail "Rust is required. Install it from https://rustup.rs and run this installer again."
  fi
fi

# --- Node.js 22 -------------------------------------------------------------
say "3/5  Node.js 22 or newer"
node_major() { node -p 'process.versions.node.split(".")[0]' 2>/dev/null || echo 0; }
if command -v node >/dev/null 2>&1 && [ "$(node_major)" -ge 22 ]; then
  info "Found: Node.js $(node --version)"
else
  if command -v node >/dev/null 2>&1; then
    info "Found Node.js $(node --version), but version 22 or newer is needed."
  else
    info "Not installed. Continuum's interface is built with Node.js."
  fi
  if command -v brew >/dev/null 2>&1 && ask "Install Node.js 22 with Homebrew (brew install node@22)?"; then
    brew install node@22
    export PATH="$(brew --prefix node@22)/bin:$PATH"
    info "Installed: Node.js $(node --version)"
  else
    fail "Node.js 22 is required. Install it from https://nodejs.org (LTS) and run this installer again."
  fi
fi

# --- Build ----------------------------------------------------------------
say "4/5  Building Continuum (the first build takes a few minutes)"
cd "$REPO/apps/desktop"
npm ci --no-audit --no-fund
npm run tauri build -- --bundles app
[ -d "$BUNDLE" ] || fail "the build finished but $BUNDLE wasn't created."
info "Built: $BUNDLE"

# --- Install --------------------------------------------------------------
say "5/5  Installing"
mkdir -p "$DEST"
TARGET="$DEST/$APP_NAME"
if [ -e "$TARGET" ]; then
  if pgrep -f "$TARGET/Contents/MacOS/" >/dev/null 2>&1; then
    info "Continuum is running from $TARGET."
    ask "Quit it so it can be replaced?" || fail "Continuum is still running; quit it and run this installer again."
    osascript -e 'quit app "Continuum"' >/dev/null 2>&1 || true
    sleep 2
  fi
  ask "Replace the existing $TARGET? Your projects and settings are kept." \
    || fail "left the existing copy in place. Nothing was changed."
  rm -rf "$TARGET"
fi
ditto "$BUNDLE" "$TARGET"
info "Installed: $TARGET"

# --- Agents ---------------------------------------------------------------
say "Coding agents"
if command -v codex >/dev/null 2>&1; then
  info "Codex CLI found ($(codex --version 2>/dev/null | head -1)). If you haven't signed in yet, run 'codex' once and choose Sign in with ChatGPT."
else
  info "Codex CLI not found. Continuum needs it to run tasks: https://developers.openai.com/codex/cli"
fi
if command -v claude >/dev/null 2>&1; then
  info "Claude Code found. Automatic Claude runs are disabled for now (see README)."
else
  info "Claude Code not found (optional): https://code.claude.com/docs/en/setup"
fi

say "Done."
if [ -z "${CONTINUUM_NO_OPEN:-}" ]; then
  open "$TARGET"
  info "Continuum is opening. Next time, open it from Launchpad, Spotlight or Applications."
fi
trap - ERR
pause_and_exit 0
