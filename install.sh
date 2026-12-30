#!/bin/sh
# Install the latest prebuilt ocs release on Linux or macOS.
set -eu

os=$(uname -s)
arch=$(uname -m)
case "$os:$arch" in
  Linux:x86_64|Linux:amd64) asset=ocs-linux-x86_64 ;;
  Linux:arm64|Linux:aarch64) asset=ocs-linux-aarch64 ;;
  Darwin:x86_64) asset=ocs-macos-x86_64 ;;
  Darwin:arm64|Darwin:aarch64) asset=ocs-macos-aarch64 ;;
  *) printf 'Unsupported platform: %s %s\n' "$os" "$arch" >&2; exit 1 ;;
esac

bin="${HOME}/.local/bin"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
mkdir -p "$bin"
curl -fsSL "https://github.com/duruoxian/ocs/releases/latest/download/$asset" -o "$tmp/ocs"
chmod +x "$tmp/ocs"
if [ -f "$bin/ocs" ]; then cp "$bin/ocs" "$tmp/ocs.previous"; fi
if ! install -m 755 "$tmp/ocs" "$bin/ocs"; then
  if [ -f "$tmp/ocs.previous" ]; then install -m 755 "$tmp/ocs.previous" "$bin/ocs"; fi
  exit 1
fi
printf 'Installed ocs to %s/ocs\n' "$bin"

case ":${PATH}:" in
  *":${bin}:"*) ;;
  *)
    case "$(basename "${SHELL:-sh}")" in
      zsh) rc="$HOME/.zshrc" ;;
      bash) rc="$HOME/.bashrc" ;;
      fish) rc="$HOME/.config/fish/config.fish" ;;
      *) rc="$HOME/.profile" ;;
    esac
    if [ "$(basename "${SHELL:-sh}")" = fish ]; then
      line="fish_add_path $bin"
    else
      line="export PATH=\"$bin:\$PATH\""
    fi
    if [ -f "$rc" ] && grep -qsF "$line" "$rc"; then
      printf '%s already configures PATH.\n' "$rc"
    else
      mkdir -p "$(dirname "$rc")"
      printf '\n# ocs\n%s\n' "$line" >> "$rc"
      printf 'Added %s to PATH in %s; reopen your terminal.\n' "$bin" "$rc"
    fi
    ;;
esac
printf 'Run ocs doctor to check session data and available tools.\n'
