import { describe, expect, it } from "vitest";
import { byteLength, formatJson, minifyJson, validateJson } from "./logic";

describe("JSON 格式化", () => {
  it("保留键顺序与数字原文", () => {
    const text = '{"b":1,"2":"x","a":[1, 12345678901234567890, 1.50e+3, {}, []],"n":null}';
    const pretty = formatJson(text);
    expect(pretty).toEqual({
      ok: true,
      lines: 12,
      output: [
        "{",
        '  "b": 1,',
        '  "2": "x",',
        '  "a": [',
        "    1,",
        "    12345678901234567890,",
        "    1.50e+3,",
        "    {},",
        "    []",
        "  ],",
        '  "n": null',
        "}",
      ].join("\n"),
    });
    expect(minifyJson(pretty.ok ? pretty.output : "")).toEqual({ ok: true, lines: 1, output: text.replace(/, /g, ",") });
    expect(formatJson('{"a":1}', "tab")).toEqual({ ok: true, lines: 3, output: '{\n\t"a": 1\n}' });
  });

  it("定位错误", () => {
    expect(validateJson('{\n  "a": 1\n  "b": 2\n}')).toEqual({ message: "缺少逗号或 }", offset: 13, line: 3, column: 3 });
    expect(validateJson('{"a":1,}')?.message).toBe("最后一项后面多了逗号");
    expect(validateJson("{'a':1}")?.message).toBe("这里应是用双引号括起的键名");
    expect(validateJson('["a\nb"]')?.message).toBe("字符串里不能直接换行或包含控制字符");
    expect(validateJson("[01]")?.message).toBe("数字格式不正确");
    expect(validateJson("")?.message).toBe("内容为空");
    expect(validateJson("[1] 2")?.message).toBe("JSON 已结束，后面还有多余内容");
    expect(validateJson('"\\u12"')?.message).toBe("\\u 后应是 4 位十六进制数");
    expect(validateJson(' {"a":"\\n\\u4e2d"} ')).toBeNull();
    expect(byteLength("中a")).toBe(4);
  });
});
