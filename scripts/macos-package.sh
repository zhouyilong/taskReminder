#!/bin/bash
# 签名 Mac 应用，并打出自动更新用的 .app.tar.gz。证书身份由 MACOS_SIGNING_IDENTITY 指定。
set -euo pipefail
version="${1:?版本号}"
app="$(find src-tauri/target/release/bundle/macos -maxdepth 1 -name '*.app' -print -quit)"
if [ -z "$app" ]; then
  echo "找不到 .app" >&2
  exit 1
fi
identity="${MACOS_SIGNING_IDENTITY:?缺少 MACOS_SIGNING_IDENTITY}"
sign_args=(--force --deep --options runtime --sign "$identity")
if [ -n "${MACOS_KEYCHAIN:-}" ]; then
  sign_args+=(--keychain "$MACOS_KEYCHAIN")
fi
/usr/bin/codesign "${sign_args[@]}" "$app"
/usr/bin/codesign --verify --deep --strict "$app"
out="src-tauri/target/release/bundle/macos/TaskReminderApp_${version}_aarch64.app.tar.gz"
COPYFILE_DISABLE=1 /usr/bin/tar -czf "$out" -C "$(dirname "$app")" "$(basename "$app")"
echo "$out"
