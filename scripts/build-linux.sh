#!/usr/bin/env bash
# 在 Linux 本机打包，默认构建发布版。--debug 供本机快速检查，不自动安装。
set -euo pipefail
[[ $(uname -s) == Linux ]] || { echo "仅支持 Linux 本机打包" >&2; exit 2; }
cd "$(dirname "$0")/../mac-app-tauri"
if [[ $# -gt 1 || ( $# == 1 && "$1" != "--debug" ) ]]; then
  echo "用法：scripts/build-linux.sh [--debug]" >&2
  exit 2
fi
pkg-config --exists libpulse dbus-1 webkit2gtk-4.1
pnpm install --frozen-lockfile
pnpm exec tauri build --ci --bundles deb "$@" -- --locked
