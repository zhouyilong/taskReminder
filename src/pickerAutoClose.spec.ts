import { describe, expect, it } from "vitest";
import { isMinutePick } from "./pickerAutoClose";

describe("isMinutePick", () => {
  it("detects a minute change in datetime-local values", () => {
    expect(isMinutePick("2026-12-03T10:30", "2026-12-03T10:45")).toBe(true);
  });

  it("ignores date or hour picks", () => {
    expect(isMinutePick("2026-12-03T10:30", "2026-12-04T10:30")).toBe(false);
    expect(isMinutePick("2026-12-03T10:30", "2026-12-03T11:30")).toBe(false);
    expect(isMinutePick("2026-12-03T10:30", "2026-12-04T10:45")).toBe(false);
  });

  it("ignores unchanged, empty or cleared values", () => {
    expect(isMinutePick("2026-12-03T10:30", "2026-12-03T10:30")).toBe(false);
    expect(isMinutePick("", "2026-12-03T10:45")).toBe(false);
    expect(isMinutePick("2026-12-03T10:30", "")).toBe(false);
  });

  it("supports time inputs and seconds", () => {
    expect(isMinutePick("08:00", "08:15")).toBe(true);
    expect(isMinutePick("08:00", "09:00")).toBe(false);
    expect(isMinutePick("2026-12-03T10:30:00", "2026-12-03T10:31:00")).toBe(true);
  });
});
