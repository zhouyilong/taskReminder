import { createServer } from "node:http";
import { mkdtemp, mkdir, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "vitest";
import { parseUploadOptions, uploadRelease } from "./upload-release.mjs";

test("uses versioned MSI and notes and streams them with a release token", async () => {
  await fixture(async ({ root, file, url, requests }) => {
    const result = await uploadRelease(parseUploadOptions(["--draft", "--overwrite"]), {
      root,
      env: { TASKREMINDER_SERVER_URL: url, TASKREMINDER_RELEASE_TOKEN: "test-token" }
    });
    expect(requests).toHaveLength(1);
    const upload = requests[0];
    expect(upload.headers["x-release-token"]).toBe("test-token");
    expect(upload.path).toBe("/api/v1/admin/releases");
    expect(upload.body).toContain('name="is_published"\r\n\r\nfalse');
    expect(upload.body).toContain('name="overwrite"\r\n\r\ntrue');
    expect(upload.body).toContain('name="version"\r\n\r\n3.0.2');
    expect(upload.body).toContain("任务提醒_3.0.2_x64_zh-CN.msi");
    expect(upload.body).toContain("test package bytes");
    expect(upload.body).toContain("测试发布说明");
    expect(result.downloadUrl).toBe(`${url}/api/v1/updates/download/test`);
    expect(file).toContain("3.0.2");
  });
});

test("logs in as an admin when token is absent and honors explicit overrides", async () => {
  await fixture(async ({ root, file, url, requests }) => {
    const notes = join(root, "custom.md");
    await writeFile(notes, "Custom release notes");
    const options = parseUploadOptions(["--version", "3.0.5-rc.2", "--file", file, "--notes", notes]);
    await uploadRelease(options, {
      root,
      env: {
        TASKREMINDER_SERVER_URL: url,
        TASKREMINDER_ADMIN_USERNAME: "admin", TASKREMINDER_ADMIN_PASSWORD: "unit-test-only"
      }
    });
    expect(requests.map(request => request.path)).toEqual(["/api/v1/auth/login", "/api/v1/admin/releases"]);
    expect(JSON.parse(requests[0].body)).toMatchObject({ username: "admin", password: "unit-test-only" });
    expect(requests[1].headers.authorization).toBe("Bearer test-admin-jwt");
    expect(requests[1].body).toContain('name="version"\r\n\r\n3.0.5-rc.2');
    expect(requests[1].body).toContain("Custom release notes");
  });
});

test("invalid SemVer and malformed server addresses fail before uploading", async () => {
  const env = { TASKREMINDER_SERVER_URL: "http://updates.example.test", TASKREMINDER_RELEASE_TOKEN: "test-token" };
  await expect(uploadRelease({ version: "../3.0.2" }, { env })).rejects.toThrow("SemVer");
  for (const url of ["ftp://updates.example.test", "http://user:secret@updates.example.test", "http://updates.example.test/?token=1"]) {
    await expect(uploadRelease({ version: "3.0.2" }, { env: { ...env, TASKREMINDER_SERVER_URL: url } })).rejects.toThrow("http://");
  }
});

async function fixture(run) {
  const root = await mkdtemp(join(tmpdir(), "task-reminder-release-test-"));
  const bundle = join(root, "src-tauri", "target", "release", "bundle", "msi");
  const notes = join(root, "docs", "release-notes");
  await mkdir(bundle, { recursive: true });
  await mkdir(notes, { recursive: true });
  const file = join(bundle, "任务提醒_3.0.2_x64_zh-CN.msi");
  await writeFile(file, "test package bytes");
  await writeFile(join(root, "package.json"), '{"version":"3.0.2"}');
  await writeFile(join(notes, "v3.0.2.md"), "测试发布说明");

  const requests = [];
  const server = createServer(async (request, response) => {
    const chunks = [];
    for await (const chunk of request) chunks.push(chunk);
    requests.push({ path: request.url, headers: request.headers, body: Buffer.concat(chunks).toString() });
    response.setHeader("Content-Type", "application/json");
    response.end(JSON.stringify(request.url === "/api/v1/auth/login"
      ? { accessToken: "test-admin-jwt", user: { role: "admin" } }
      : { version: "3.0.2", downloadUrl: "/api/v1/updates/download/test", isPublished: false }));
  });
  await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
  try {
    await run({ root, file, url: `http://127.0.0.1:${server.address().port}`, requests });
  } finally {
    await new Promise(resolve => server.close(resolve));
    await rm(root, { recursive: true, force: true });
  }
}
