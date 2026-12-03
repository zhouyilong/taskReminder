import { describe, expect, it } from "vitest";
import { buildVersionBadge, downloadPercent } from "./update";
import type { ReleaseInfo, UpdaterSnapshot } from "./types";

const release: ReleaseInfo = {
  id: "r1", version: "3.0.7", platform: "windows-x86_64", fileName: "a.msi", fileSize: 2000,
  sha256: "ab", notes: "", publishedAt: "2026-12-01T00:00:00Z", downloadUrl: "/d"
};

const snapshot = (patch: Partial<UpdaterSnapshot> = {}): UpdaterSnapshot => ({
  revision: 1, phase: "idle", release: null, currentVersion: "3.0.6", platformSupported: true,
  serverUrl: "", secureTransport: true, lastCheckAt: null, downloadedBytes: 0, error: null, ...patch
});

describe("buildVersionBadge", () => {
  it("is always clickable to check for updates when idle", () => {
    expect(buildVersionBadge(null, "3.0.6")).toMatchObject({ highlight: false, action: "check", hint: "", busy: false });
    const view = buildVersionBadge(snapshot(), "3.0.6");
    expect(view).toMatchObject({ action: "check", hint: "", progress: null });
    expect(view.title).toBe("当前版本 v3.0.6，点击检查更新");
  });

  it("shows checking as busy without action", () => {
    expect(buildVersionBadge(snapshot({ phase: "checking" }), "3.0.6"))
      .toMatchObject({ busy: true, hint: "检查中…", action: null, highlight: false });
  });

  it("confirms the latest version only right after a manual check", () => {
    expect(buildVersionBadge(snapshot({ lastCheckAt: "2026-12-01 10:00:00" }), "3.0.6", "latest"))
      .toMatchObject({ hint: "已是最新", action: "check", danger: false });
    expect(buildVersionBadge(snapshot({ lastCheckAt: "2026-12-01 10:00:00" }), "3.0.6").hint).toBe("");
  });

  it("keeps background check failures quiet until the user checks", () => {
    const failed = snapshot({ phase: "error", error: "网络不可用" });
    expect(buildVersionBadge(failed, "3.0.6")).toMatchObject({ danger: false, hint: "", action: "check" });
    const view = buildVersionBadge(failed, "3.0.6", "failed");
    expect(view).toMatchObject({ danger: true, hint: "检查失败", action: "check" });
    expect(view.title).toContain("网络不可用");
  });

  it("flags a failed download for retry", () => {
    expect(buildVersionBadge(snapshot({ phase: "error", release, error: "校验失败" }), "3.0.6"))
      .toMatchObject({ danger: true, hint: "更新失败", action: "check" });
  });

  it("downloads an available release when supported, otherwise shows the notes", () => {
    expect(buildVersionBadge(snapshot({ phase: "available", release }), "3.0.6"))
      .toMatchObject({ highlight: true, hint: "有新版本", action: "check" });
    expect(buildVersionBadge(snapshot({ phase: "available", release, platformSupported: false }), "3.0.6").action)
      .toBe("notes");
  });

  it("shows download progress on the badge", () => {
    const view = buildVersionBadge(snapshot({ phase: "downloading", release, downloadedBytes: 1000 }), "3.0.6");
    expect(view).toMatchObject({ busy: true, progress: 50, hint: "下载中 50%", action: null, highlight: false });
    expect(view.title).toContain("v3.0.7");
    expect(buildVersionBadge(snapshot({ phase: "verifying", release, downloadedBytes: 2000 }), "3.0.6"))
      .toMatchObject({ busy: true, progress: 100, hint: "校验中…", action: null });
  });

  it("announces a ready release and installs on click", () => {
    const view = buildVersionBadge(snapshot({ phase: "ready", release }), "3.0.6");
    expect(view).toMatchObject({ highlight: true, hint: "新版本 v3.0.7，点击安装", action: "install", busy: false });
    expect(view.title).toContain("v3.0.7");
  });

  it("shows installing state without action", () => {
    expect(buildVersionBadge(snapshot({ phase: "installing", release }), "3.0.6"))
      .toMatchObject({ highlight: true, busy: true, hint: "正在安装…", action: null });
  });
});

describe("downloadPercent", () => {
  it("clamps and floors the percentage", () => {
    expect(downloadPercent(snapshot({ release, downloadedBytes: 1999 }))).toBe(99);
    expect(downloadPercent(snapshot({ release, downloadedBytes: 5000 }))).toBe(100);
    expect(downloadPercent(snapshot({ release: { ...release, fileSize: 0 }, downloadedBytes: 10 }))).toBe(0);
    expect(downloadPercent(snapshot())).toBe(0);
  });
});
