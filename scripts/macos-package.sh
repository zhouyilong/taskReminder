#!/bin/bash
# 签名 Mac 应用，并用已签名的 .app 同时打出自动更新用的 .app.tar.gz 与首次安装用的 .dmg。
# 证书身份由 MACOS_SIGNING_IDENTITY 指定；两份产物包含同一个已签名的 .app，确保自动更新时签名身份一致。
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

tar_out="src-tauri/target/release/bundle/macos/TaskReminderApp_${version}_aarch64.app.tar.gz"
COPYFILE_DISABLE=1 /usr/bin/tar -czf "$tar_out" -C "$(dirname "$app")" "$(basename "$app")"
echo "$tar_out"

dmg_dir="src-tauri/target/release/bundle/dmg"
mkdir -p "$dmg_dir"
dmg_out="${dmg_dir}/TaskReminderApp_${version}_aarch64.dmg"
stage="$(mktemp -d "${TMPDIR:-/tmp}/taskreminder-dmg.XXXXXX")"
trap 'rm -rf "$stage"' EXIT
cp -R "$app" "$stage/"
ln -s /Applications "$stage/Applications"
rm -f "$dmg_out"
/usr/bin/hdiutil create -volname "任务提醒" -srcfolder "$stage" -ov -format UDZO "$dmg_out"
echo "$dmg_out"
