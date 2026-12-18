import { describe, expect, it } from "vitest";
import {
  childCounts,
  expiryText,
  invalidReason,
  parseShareText,
  PASSWORD_ALPHABET,
  passwordError,
  randomPassword,
  sharedAttachment,
  shareLink,
  shareLinkCode,
  shareText
} from "./share";
import type { SharedNode } from "./types";

const share = { code: "Ab12Cd34Ef", url: null, password: "k7m2", title: "资料" };

describe("微盘分享", () => {
  it("随机提取码只用不易看错的字符", () => {
    expect(randomPassword(() => 0)).toBe("aaaa");
    expect(randomPassword(() => 0.9999)).toBe("9999");
    for (let i = 0; i < 50; i += 1) {
      const value = randomPassword();
      expect(value).toHaveLength(4);
      expect([...value].every(c => PASSWORD_ALPHABET.includes(c))).toBe(true);
      expect(passwordError(value)).toBe("");
    }
  });

  it("提取码规则与服务端一致", () => {
    expect(passwordError(" AB12 ")).toBe("");
    expect(passwordError("12345678")).toBe("");
    for (const bad of ["abc", "123456789", "ab c", "ab-1", "提取码12"]) expect(passwordError(bad)).not.toBe("");
  });

  it("拼出链接与分享文案", () => {
    expect(shareLink(share, "http://1.2.3.4:8080/")).toBe("http://1.2.3.4:8080/s/Ab12Cd34Ef");
    expect(shareLink(share, "http://x", true)).toBe("http://x/s/Ab12Cd34Ef?pwd=k7m2");
    expect(shareLink({ ...share, url: "https://a.com/t/s/Ab12Cd34Ef" }, "http://x")).toBe("https://a.com/t/s/Ab12Cd34Ef");
    expect(shareLink({ ...share, password: null }, "http://x", true)).toBe("http://x/s/Ab12Cd34Ef");
    expect(shareText(share, "http://x")).toBe("「资料」来自任务提醒微盘的分享\n链接：http://x/s/Ab12Cd34Ef\n提取码：k7m2");
  });

  it("从粘贴的文字里识别分享码与提取码", () => {
    expect(parseShareText(shareText(share, "http://x"))).toEqual({ code: "Ab12Cd34Ef", password: "k7m2" });
    expect(parseShareText("http://x/s/Ab12Cd34Ef?pwd=K7M2")).toEqual({ code: "Ab12Cd34Ef", password: "k7m2" });
    expect(parseShareText("http://x/s/Ab12Cd34Ef")).toEqual({ code: "Ab12Cd34Ef", password: "" });
    expect(parseShareText("  Ab12Cd34Ef ")).toEqual({ code: "Ab12Cd34Ef", password: "" });
    expect(parseShareText("链接 http://x/s/Ab12Cd34Ef 提取码 ab12")).toEqual({ code: "Ab12Cd34Ef", password: "ab12" });
    expect(parseShareText("http://x/s/Ab12Cd34Ef9")).toBeNull();
    expect(parseShareText("随便写点什么")).toBeNull();
  });

  it("聊天里的分享链接", () => {
    expect(shareLinkCode("http://x:8080/s/Ab12Cd34Ef")).toEqual({ code: "Ab12Cd34Ef", password: "" });
    expect(shareLinkCode("https://a.com/task/s/Ab12Cd34Ef/?pwd=AB12")).toEqual({ code: "Ab12Cd34Ef", password: "ab12" });
    expect(shareLinkCode("https://a.com/s/Ab12Cd34Ef/more")).toBeNull();
    expect(shareLinkCode("ftp://a.com/s/Ab12Cd34Ef")).toBeNull();
    expect(shareLinkCode("不是链接")).toBeNull();
  });

  it("有效期与失效原因", () => {
    const now = Date.parse("2026-12-17T00:00:00Z");
    expect(expiryText(null, now)).toBe("永久有效");
    expect(expiryText("2026-12-24T00:00:00Z", now)).toBe("7 天后过期");
    expect(expiryText("2026-12-23T23:00:00Z", now)).toBe("7 天后过期");
    expect(expiryText("2026-12-18T00:00:00Z", now)).toBe("24 小时后过期");
    expect(expiryText("2026-12-17T05:30:00Z", now)).toBe("6 小时后过期");
    expect(expiryText("2026-12-17T00:10:00Z", now)).toBe("1 小时后过期");
    expect(expiryText("2026-12-16T00:00:00Z", now)).toBe("已过期");
    expect(invalidReason({ status: "invalid", liveCount: 0, spaceName: "" })).toBe("分享的文件已被删除");
    expect(invalidReason({ status: "invalid", liveCount: 2, spaceName: "" })).toBe("你已不能访问这个微盘");
    expect(invalidReason({ status: "active", liveCount: 2, spaceName: "" })).toBe("");
  });

  it("分享里的文件转成附件", () => {
    const node = (id: string, parentId: string | null, sha256 = "s"): SharedNode => ({
      id,
      parentId,
      kind: sha256 ? "file" : "folder",
      name: id,
      size: 3,
      mime: "image/png",
      sha256,
      thumbnailSha256: null,
      updatedAt: ""
    });
    expect(sharedAttachment(node("a", null)).available).toBe(true);
    expect(sharedAttachment(node("b", null, "")).available).toBe(false);
    expect(childCounts([node("f", null, ""), node("a", "f"), node("b", "f")]).get("f")).toBe(2);
  });
});
