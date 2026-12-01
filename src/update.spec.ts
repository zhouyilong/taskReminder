import { describe, expect, it } from "vitest";
import { buildVersionBadge } from "./update";
import type { ReleaseInfo, UpdaterSnapshot } from "./types";

const release: ReleaseInfo = {
  id: "r1", version: "3.0.7", platform: "windows-x86_64", fileName: "a.msi", fileSize: 1,
  sha256: "ab", notes: "", publishedAt: "2026-12-01T00:00:00Z", downloadUrl: "/d"
};

const snapshot = (patch: Partial<UpdaterSnapshot> = {}): UpdaterSnapshot => ({
  revision: 1, phase: "idle", release: null, currentVersion: "3.0.6", platformSupported: true,
  serverUrl: "", secureTransport: true, lastCheckAt: null, downloadedBytes: 0, error: null, ...patch
});

describe("buildVersionBadge", () => {
  it("stays quiet without a new release", () => {
    expect(buildVersionBadge(null, "3.0.6")).toMatchObject({ highlight: false, action: null, hint: "" });
    expect(buildVersionBadge(snapshot(), "3.0.6").title).toBe("当前版本 v3.0.6");
  });

  it("does not interrupt while downloading in the background", () => {
    const view = buildVersionBadge(snapshot({ phase: "downloading", release }), "3.0.6");
    expect(view.highlight).toBe(false);
    expect(view.action).toBeNull();
  });

  it("highlights a ready release and installs on click", () => {
    const view = buildVersionBadge(snapshot({ phase: "ready", release }), "3.0.6");
    expect(view).toMatchObject({ highlight: true, hint: "有新版本", action: "install" });
    expect(view.title).toContain("v3.0.7");
  });

  it("starts download for an available release", () => {
    expect(buildVersionBadge(snapshot({ phase: "available", release }), "3.0.6").action).toBe("download");
  });

  it("shows installing state without action", () => {
    expect(buildVersionBadge(snapshot({ phase: "installing", release }), "3.0.6"))
      .toMatchObject({ highlight: true, hint: "正在安装…", action: null });
  });
});
