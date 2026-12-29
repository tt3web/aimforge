import { describe, expect, it } from "vitest";
import {
  clamp,
  formatBytes,
  formatDuration,
  hex,
  lerp,
  matchesQuery,
  offsetHex,
  offsetPlain,
  parseOffset,
  percent,
  pluralize,
  relativeTime,
  uid,
} from "@/lib/utils";

describe("address formatting", () => {
  it("pads to a 12-digit 64-bit hex string and accepts bigint", () => {
    expect(hex(0)).toBe("0x000000000000");
    expect(hex(0x7ff610040000)).toBe("0x7FF610040000");
    expect(hex(0x7ff610040000n)).toBe("0x7FF610040000");
    expect(hex(0x1a0, 4)).toBe("0x01A0");
    expect(hex(0x20000000010000)).toBe("0x20000000010000");
    expect(hex(-5)).toBe("0x000000000000");
  });

  it("formats signed offsets the way the preset editor shows them", () => {
    expect(offsetHex(0)).toBe("0x0");
    expect(offsetHex(0x1a0)).toBe("+0x1A0");
    expect(offsetHex(-0x40)).toBe("-0x40");
    expect(offsetPlain(0x18)).toBe("0x18");
    expect(offsetPlain(-0x18)).toBe("-0x18");
  });

  it("parses 0x, h-suffixed, bare-hex with letters and plain decimal, with an optional sign", () => {
    expect(parseOffset("0x1A0")).toBe(416);
    expect(parseOffset("0X1a0")).toBe(416);
    expect(parseOffset("1A0h")).toBe(416);
    expect(parseOffset("1a0")).toBe(416);
    expect(parseOffset("416")).toBe(416);
    expect(parseOffset("0x0")).toBe(0);
    expect(parseOffset("  -0x40 ")).toBe(-64);
    expect(parseOffset("+0x18")).toBe(24);
    expect(parseOffset("0x1_0")).toBe(16);
    expect(parseOffset("1A0")).toBe(416);
  });

  it("returns null for empty and garbage input, and refuses offsets above i32", () => {
    expect(parseOffset("")).toBeNull();
    expect(parseOffset("   ")).toBeNull();
    expect(parseOffset("0x")).toBeNull();
    expect(parseOffset("12g")).toBeNull();
    expect(parseOffset("0x1 0")).toBeNull();
    expect(parseOffset("0x80000000")).toBeNull();
    expect(parseOffset("0x7fffffff")).toBe(0x7fffffff);
  });
});

describe("search and numbers", () => {
  it("matches queries case-insensitively across fields and treats empty as match-all", () => {
    expect(matchesQuery("", "anything", null)).toBe(true);
    expect(matchesQuery("kest", "Kestrel Strike", "kestrel.exe")).toBe(true);
    expect(matchesQuery("  EAC ", "Kestrel Strike", null, "EAC")).toBe(true);
    expect(matchesQuery("battleye", "Kestrel Strike", "EAC")).toBe(false);
  });

  it("clamps and lerps", () => {
    expect(clamp(5, 0, 3)).toBe(3);
    expect(clamp(-2, 0, 3)).toBe(0);
    expect(lerp(10, 20, 0.25)).toBe(12.5);
  });

  it("formats byte sizes with binary units", () => {
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(2048)).toBe("2.0 KiB");
    expect(formatBytes(1024 * 1024 * 3)).toBe("3.0 MiB");
    expect(formatBytes(1024 ** 3 * 1.5)).toBe("1.50 GiB");
  });

  it("formats durations compactly", () => {
    expect(formatDuration(0)).toBe("0s");
    expect(formatDuration(Number.NaN)).toBe("0s");
    expect(formatDuration(240)).toBe("240ms");
    expect(formatDuration(12_000)).toBe("12s");
    expect(formatDuration(125_000)).toBe("2m 05s");
    expect(formatDuration(3_720_000)).toBe("1h 02m");
  });

  it("percent and pluralize", () => {
    expect(percent(0.256)).toBe("26%");
    expect(percent(Number.NaN)).toBe("—");
    expect(pluralize(1, "byte")).toBe("1 byte");
    expect(pluralize(0, "byte")).toBe("0 bytes");
    expect(pluralize(2, "match", "matches")).toBe("2 matches");
  });
});

describe("relative time", () => {
  const now = Date.parse("2026-03-10T12:00:00.000Z");
  it("returns just now inside 45 seconds and units beyond that", () => {
    expect(relativeTime(new Date(now - 10_000).toISOString(), now)).toBe("just now");
    expect(relativeTime(new Date(now - 30 * 60_000).toISOString(), now)).toBe("30m ago");
    expect(relativeTime(new Date(now - 5 * 3_600_000).toISOString(), now)).toBe("5h ago");
    expect(relativeTime(new Date(now - 3 * 86_400_000).toISOString(), now)).toBe("3d ago");
    expect(relativeTime(null, now)).toBe("never");
    expect(relativeTime("not-a-date", now)).toBe("never");
  });
});

describe("uid", () => {
  it("prefixes and keeps ids url-safe and unique", () => {
    const a = uid("preset");
    const b = uid("preset");
    expect(a).toMatch(/^preset_[0-9a-f]{12}$/);
    expect(a).not.toBe(b);
  });
});
