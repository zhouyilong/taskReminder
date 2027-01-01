import { describe, expect, it } from "vitest";
import { acceleratorFromEvent, formatAccelerator } from "./shortcut";

const press = (code: string, modifiers: Partial<KeyboardEvent> = {}) =>
  ({ key: code, code, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, ...modifiers }) as KeyboardEvent;

describe("global shortcuts", () => {
  it("keeps the Windows accelerators and wording", () => {
    expect(acceleratorFromEvent(press("KeyN", { ctrlKey: true, altKey: true }), false)).toBe("CommandOrControl+Alt+N");
    expect(acceleratorFromEvent(press("KeyN", { metaKey: true }), false)).toBe("CommandOrControl+N");
    expect(acceleratorFromEvent(press("KeyN", { shiftKey: true }), false)).toBeNull();
    expect(acceleratorFromEvent(press("F5"), false)).toBe("F5");
    expect(formatAccelerator("CommandOrControl+Alt+Shift+N", false)).toBe("Ctrl + Alt + Shift + N");
    expect(formatAccelerator("", false)).toBe("未设置");
  });

  it("tells ⌘ and ⌃ apart on a Mac", () => {
    expect(acceleratorFromEvent(press("KeyN", { metaKey: true, altKey: true }), true)).toBe("CommandOrControl+Alt+N");
    expect(acceleratorFromEvent(press("KeyN", { ctrlKey: true }), true)).toBe("Control+N");
    expect(acceleratorFromEvent(press("KeyN", { shiftKey: true }), true)).toBeNull();
    expect(formatAccelerator("CommandOrControl+Alt+N", true)).toBe("⌘ + ⌥ + N");
    expect(formatAccelerator("Control+Shift+N", true)).toBe("⌃ + ⇧ + N");
  });
});
