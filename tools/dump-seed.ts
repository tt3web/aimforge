/**
 * Single-source seed dump.
 *
 * The TypeScript fixtures in `src/lib/seed.ts` (catalog, presets, settings) and
 * `src/lib/mock.ts` (demo sessions) are the ONLY source of seed data. This
 * script serializes them into `crates/aimforge-core/seed.json`, which the Rust
 * core embeds with `include_str!` and writes into SQLite on first run (plus a
 * mirror copy in `src-tauri/seed.json` while the legacy shell is kept).
 *
 *   npm run seed:dump
 *
 * Build: `vite build --ssr tools/dump-seed.ts --outDir .tmp/seed-dump` then
 * `node .tmp/seed-dump/dump-seed.js` (see package.json).
 */
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import { seedCatalog, seedPresets, seedSettings } from "@/lib/seed";
import { seedSessions } from "@/lib/mock";

const outputs = [
  path.resolve(process.cwd(), "crates/aimforge-core/seed.json"),
  path.resolve(process.cwd(), "src-tauri/seed.json"),
];
const bundle = {
  generatedAt: new Date().toISOString(),
  catalog: seedCatalog(),
  presets: seedPresets(),
  settings: seedSettings(),
  sessions: seedSessions(),
};

for (const out of outputs) {
  mkdirSync(path.dirname(out), { recursive: true });
  writeFileSync(out, `${JSON.stringify(bundle, null, 2)}\n`, "utf8");
}

const builtin = bundle.presets.filter((p) => p.builtin).length;
console.log(
  `seed.json: ${bundle.catalog.length} games · ${bundle.presets.length} presets (${builtin} built-in) · ` +
    `${bundle.sessions.length} sessions (${bundle.sessions.reduce((n, s) => n + s.logs.length, 0)} log lines) -> ${outputs.join(", ")}`,
);
