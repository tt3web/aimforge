import type { DiffEntry } from "@/schemas";

const SKIP_KEYS = new Set(["updatedAt", "createdAt"]);

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function keyedArrayLabel(items: unknown[]): string[] | null {
  if (items.length === 0) return [];
  if (items.every((item) => isRecord(item) && typeof item.id === "string")) {
    return items.map((item) => String((item as { id: string }).id));
  }
  return null;
}

function flatten(value: unknown, path: string, out: Map<string, string>): void {
  if (value === null || value === undefined) {
    out.set(path, "—");
    return;
  }
  if (Array.isArray(value)) {
    const labels = keyedArrayLabel(value);
    if (value.length === 0) {
      out.set(path, "[]");
      return;
    }
    if (labels) {
      value.forEach((item, index) => flatten(item, `${path}[${labels[index]}]`, out));
      return;
    }
    if (value.every((item) => typeof item !== "object" || item === null)) {
      out.set(path, value.join(", "));
      return;
    }
    value.forEach((item, index) => flatten(item, `${path}[${index}]`, out));
    return;
  }
  if (isRecord(value)) {
    for (const [key, child] of Object.entries(value)) {
      if (SKIP_KEYS.has(key) && path === "") continue;
      flatten(child, path ? `${path}.${key}` : key, out);
    }
    return;
  }
  out.set(path, String(value));
}

/** Flatten two objects to leaf paths and return the paths whose values differ. */
export function diffValues(before: unknown, after: unknown): DiffEntry[] {
  const a = new Map<string, string>();
  const b = new Map<string, string>();
  flatten(before, "", a);
  flatten(after, "", b);
  const keys = new Set([...a.keys(), ...b.keys()]);
  const entries: DiffEntry[] = [];
  for (const key of [...keys].sort()) {
    const prev = a.get(key);
    const next = b.get(key);
    if (prev !== next) {
      entries.push({ path: key || "(preset)", before: prev ?? "∅", after: next ?? "∅" });
    }
  }
  return entries;
}
