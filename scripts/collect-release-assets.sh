#!/usr/bin/env bash
# Copies the installers Tauri built into one folder, with names without spaces, e.g.
# Adaptive-AI-Runtime_0.1.0_x64-setup.exe. Fails if an expected installer is missing.
# Usage: scripts/collect-release-assets.sh <linux|windows> <version> <output-dir>
set -euo pipefail

platform=${1:?platform: linux or windows}
version=${2:?version, e.g. 0.1.0}
out=${3:?output directory}
bundle=${BUNDLE_DIR:-target/release/bundle}
name="Adaptive-AI-Runtime_${version}"

mkdir -p "$out"

# Exactly one file must match, so a stale or missing build is never published
copy_one() {
  local pattern=$1 target=$2
  local matches=()
  shopt -s nullglob
  matches=($pattern)
  shopt -u nullglob
  if [ "${#matches[@]}" -ne 1 ]; then
    echo "error: expected one file for $pattern, found ${#matches[@]}" >&2
    exit 1
  fi
  cp "${matches[0]}" "$out/$target"
  echo "$out/$target"
}

case "$platform" in
  linux)
    copy_one "$bundle/deb/*_${version}_amd64.deb" "${name}_amd64.deb"
    copy_one "$bundle/rpm/*-${version}-1.x86_64.rpm" "${name}_x86_64.rpm"
    copy_one "$bundle/appimage/*_${version}_amd64.AppImage" "${name}_x86_64.AppImage"
    ;;
  windows)
    copy_one "$bundle/nsis/*_${version}_x64-setup.exe" "${name}_x64-setup.exe"
    # One MSI per installer language
    for language in en-US es-ES; do
      copy_one "$bundle/msi/*_${version}_x64_${language}.msi" "${name}_x64_${language}.msi"
    done
    ;;
  *)
    echo "error: unknown platform $platform" >&2
    exit 1
    ;;
esac
