import { clsx, type ClassValue } from "clsx";
import { twMerge } from "tailwind-merge";

export function cn(...inputs: ClassValue[]): string {
  return twMerge(clsx(inputs));
}

export function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

export function lerp(a: number, b: number, t: number): number {
  return a + (b - a) * t;
}

/** Format a numeric address as a zero-padded 64-bit hex string. */
export function hex(value: number | bigint, pad = 12): string {
  const v = typeof value === "bigint" ? value : BigInt(Math.max(0, Math.trunc(value)));
  return `0x${v.toString(16).toUpperCase().padStart(pad, "0")}`;
}

/** Format a signed displacement / offset as +0x1A0 / -0x40 / 0x0. */
export function offsetHex(value: number): string {
  if (value === 0) return "0x0";
  const abs = Math.abs(value).toString(16).toUpperCase();
  return value < 0 ? `-0x${abs}` : `+0x${abs}`;
}

export function offsetPlain(value: number): string {
  if (value === 0) return "0x0";
  return value < 0 ? `-0x${Math.abs(value).toString(16).toUpperCase()}` : `0x${value.toString(16).toUpperCase()}`;
}

/** Parse "0x1A0", "1A0h", "1a0" or decimal "416". Returns null on garbage. */
export function parseOffset(text: string): number | null {
  const t = text.trim().replace(/_/g, "");
  if (t === "") return null;
  const negative = t.startsWith("-");
  const body = t.replace(/^[+-]/, "");
  let value: number;
  if (/^0x[0-9a-f]+$/i.test(body)) value = Number.parseInt(body.slice(2), 16);
  else if (/^[0-9a-f]+h$/i.test(body)) value = Number.parseInt(body.slice(0, -1), 16);
  else if (/^[0-9a-f]+$/i.test(body) && /[a-f]/i.test(body)) value = Number.parseInt(body, 16);
  else if (/^\d+$/.test(body)) value = Number.parseInt(body, 10);
  else return null;
  if (!Number.isFinite(value) || value > 0x7fffffff) return null;
  return negative ? -value : value;
}

const RELATIVE_STEPS: [limit: number, divisor: number, unit: Intl.RelativeTimeFormatUnit][] = [
  [60_000, 1000, "second"],
  [3_600_000, 60_000, "minute"],
  [86_400_000, 3_600_000, "hour"],
  [604_800_000, 86_400_000, "day"],
];

const rtf = new Intl.RelativeTimeFormat("en", { numeric: "auto", style: "narrow" });

export function relativeTime(iso: string | null | undefined, now: number = Date.now()): string {
  if (!iso) return "never";
  const then = Date.parse(iso);
  if (Number.isNaN(then)) return "never";
  const delta = then - now;
  const abs = Math.abs(delta);
  if (abs < 45_000) return "just now";
  for (const [limit, divisor, unit] of RELATIVE_STEPS) {
    if (abs < limit) return rtf.format(Math.round(delta / divisor), unit);
  }
  const days = Math.round(delta / 86_400_000);
  if (Math.abs(days) < 30) return rtf.format(Math.round(days / 7), "week");
  return new Date(then).toLocaleDateString("en", { month: "short", day: "numeric", year: "numeric" });
}

export function formatDuration(ms: number): string {
  if (!Number.isFinite(ms) || ms <= 0) return "0s";
  if (ms < 1000) return `${Math.round(ms)}ms`;
  const totalSeconds = Math.round(ms / 1000);
  const h = Math.floor(totalSeconds / 3600);
  const m = Math.floor((totalSeconds % 3600) / 60);
  const s = totalSeconds % 60;
  if (h > 0) return `${h}h ${String(m).padStart(2, "0")}m`;
  if (m > 0) return `${m}m ${String(s).padStart(2, "0")}s`;
  return `${s}s`;
}

export function formatClock(ms: number): string {
  if (ms < 60_000) return `${(ms / 1000).toFixed(1)}s`;
  const m = Math.floor(ms / 60_000);
  const s = Math.floor((ms % 60_000) / 1000);
  return `${m}:${String(s).padStart(2, "0")}`;
}

export function formatTimestamp(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "—";
  return d.toLocaleString("en", { month: "short", day: "2-digit", hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false });
}

export function formatTime(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "--:--:--";
  return d.toLocaleTimeString("en", { hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false });
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KiB`;
  if (bytes < 1024 ** 3) return `${(bytes / 1024 ** 2).toFixed(1)} MiB`;
  return `${(bytes / 1024 ** 3).toFixed(2)} GiB`;
}

export function formatNumber(value: number, digits = 1): string {
  if (!Number.isFinite(value)) return "—";
  return value.toFixed(digits);
}

export function percent(value: number, digits = 0): string {
  if (!Number.isFinite(value)) return "—";
  return `${(value * 100).toFixed(digits)}%`;
}

export function uid(prefix: string): string {
  const bytes = new Uint8Array(6);
  crypto.getRandomValues(bytes);
  const tail = Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
  return `${prefix}_${tail}`;
}

export function clone<T>(value: T): T {
  return structuredClone(value);
}

export function pluralize(count: number, singular: string, plural?: string): string {
  return `${count} ${count === 1 ? singular : (plural ?? `${singular}s`)}`;
}

/** Case-insensitive substring match across a set of fields. */
export function matchesQuery(query: string, ...fields: (string | null | undefined)[]): boolean {
  const q = query.trim().toLowerCase();
  if (!q) return true;
  return fields.some((f) => (f ?? "").toLowerCase().includes(q));
}
