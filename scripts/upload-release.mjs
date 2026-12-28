import { openAsBlob } from "node:fs";
import { access, readFile } from "node:fs/promises";
import { basename, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

const PROJECT_ROOT = fileURLToPath(new URL("../", import.meta.url));
const DEFAULT_SERVER_URL = "http://104.168.101.151:8080";
const PLATFORM = "windows-x86_64";

export function parseUploadOptions(args) {
  const { values } = parseArgs({
    args,
    options: {
      version: { type: "string" },
      file: { type: "string" },
      notes: { type: "string" },
      draft: { type: "boolean", default: false },
      overwrite: { type: "boolean", default: false },
      platform: { type: "string" },
      help: { type: "boolean", short: "h", default: false }
    }
  });
  return values;
}

function validateVersion(version) {
  const match = /^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?$/.exec(version);
  if (!match || version.length > 32 || match[4]?.split(".").some(part => /^0[0-9]+$/.test(part))) {
    throw new Error("版本号必须是合法的 SemVer（不含 +build 元数据）。");
  }
  return version;
}

function serverAddress(raw) {
  const url = new URL(raw.trim());
  if (!["http:", "https:"].includes(url.protocol) || url.username || url.password || url.search || url.hash) {
    throw new Error("发布服务地址必须是不含账号、查询参数的 http:// 或 https:// 地址。请检查 TASKREMINDER_SERVER_URL。");
  }
  return url.href.replace(/\/+$/, "");
}

async function findInstaller(root, version, platform) {
  if (platform === "darwin-aarch64") {
    const bundle = join(root, "src-tauri", "target", "release", "bundle", "macos");
    const file = join(bundle, `TaskReminderApp_${version}_aarch64.app.tar.gz`);
    try {
      await access(file);
      return file;
    } catch (error) {
      if (error.code !== "ENOENT") throw error;
    }
    throw new Error(`找不到 v${version} 的 Mac 更新包，请先构建或通过 --file 指定。`);
  }
  const bundle = join(root, "src-tauri", "target", "release", "bundle", "msi");
  for (const file of [`任务提醒_${version}_x64_zh-CN.msi`, `TaskReminderApp_${version}_x64_zh-CN.msi`]) {
    const candidate = join(bundle, file);
    try {
      await access(candidate);
      return candidate;
    } catch (error) {
      if (error.code !== "ENOENT") throw error;
    }
  }
  throw new Error(`找不到 v${version} 的 MSI，请先构建或通过 --file 指定安装包。`);
}

async function responseJson(response, action) {
  const payload = await response.json().catch(() => null);
  if (!response.ok || !payload) {
    throw new Error(`${action}失败（HTTP ${response.status}）${payload?.message ? ` · ${payload.message}` : ""}`);
  }
  return payload;
}

export async function uploadRelease(options, { env = process.env, root = PROJECT_ROOT } = {}) {
  const version = validateVersion(options.version ?? JSON.parse(await readFile(join(root, "package.json"), "utf8")).version);
  const server = serverAddress(env.TASKREMINDER_SERVER_URL || env.TASK_REMINDER_DEFAULT_SERVER_URL || DEFAULT_SERVER_URL);
  const platform = options.platform || PLATFORM;
  if (platform !== "windows-x86_64" && platform !== "darwin-aarch64") {
    throw new Error("平台只能是 windows-x86_64 或 darwin-aarch64。");
  }
  const file = options.file ? resolve(options.file) : await findInstaller(root, version, platform);
  if (platform === "windows-x86_64" && !/\.msi$/i.test(file)) throw new Error("安装包必须是 .msi 文件。");
  if (platform === "darwin-aarch64" && !/\.tar\.gz$/i.test(file)) throw new Error("Mac 更新包必须是 .tar.gz 文件。");
  const packageBlob = await openAsBlob(file, { type: "application/octet-stream" });
  if (!packageBlob.size) throw new Error("安装包不能为空。");
  const notes = await readFile(options.notes ? resolve(options.notes) : join(root, "docs", "release-notes", `v${version}.md`), "utf8");
  if (Buffer.byteLength(notes) > 65535) throw new Error("更新说明不能超过 65535 字节。");

  const headers = new Headers();
  if (env.TASKREMINDER_RELEASE_TOKEN?.trim()) {
    headers.set("X-Release-Token", env.TASKREMINDER_RELEASE_TOKEN.trim());
  } else {
    const username = env.TASKREMINDER_ADMIN_USERNAME;
    const password = env.TASKREMINDER_ADMIN_PASSWORD;
    if (!username || !password) {
      throw new Error("请设置 TASKREMINDER_RELEASE_TOKEN，或设置 TASKREMINDER_ADMIN_USERNAME 和 TASKREMINDER_ADMIN_PASSWORD。");
    }
    const login = await responseJson(await fetch(`${server}/api/v1/auth/login`, {
      method: "POST",
      redirect: "error",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ username, password, deviceId: "release-upload", deviceName: "Release uploader" })
    }), "登录");
    if (!login.accessToken || login.user?.role !== "admin") throw new Error("发布需要管理员账号。");
    headers.set("Authorization", `Bearer ${login.accessToken}`);
  }

  const form = new FormData();
  form.set("version", version);
  form.set("platform", platform);
  form.set("notes", notes);
  form.set("is_published", String(!options.draft));
  form.set("overwrite", String(Boolean(options.overwrite)));
  form.set("file", packageBlob, basename(file));
  const release = await responseJson(await fetch(`${server}/api/v1/admin/releases`, {
    method: "POST",
    redirect: "error",
    headers,
    body: form
  }), "上传更新包");
  return { ...release, downloadUrl: `${server}${release.downloadUrl}` };
}

async function main() {
  const options = parseUploadOptions(process.argv.slice(2));
  if (options.help) {
    console.log("pnpm release:upload [--version 3.0.2] [--platform windows-x86_64|darwin-aarch64] [--file <安装包>] [--notes <说明文件>] [--draft] [--overwrite]");
    return;
  }
  const release = await uploadRelease(options);
  console.log(`版本 v${release.version} · ${release.fileSize} 字节 · ${release.isPublished ? "已发布" : "未发布"}`);
  console.log(`SHA-256 ${release.sha256}`);
  console.log(`下载地址 ${release.downloadUrl}`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch(error => {
    console.error(error.message);
    process.exitCode = 1;
  });
}
