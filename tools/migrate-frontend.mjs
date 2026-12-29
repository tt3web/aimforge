// One-shot frontend migration from Tauri globals to the Electron bridge.
// Asserts each old snippet exists exactly once before replacing it.
import { readFileSync, writeFileSync } from "node:fs";

const root = new URL("../", import.meta.url);
const patches = [];

function patch(file, oldText, newText) {
  patches.push({ file, oldText, newText });
}

patch(
  "src/layout/Topbar.tsx",
  `import { isTauriRuntime } from "@/lib/ipc";
import { cn } from "@/lib/utils";

async function windowAction(action: "minimize" | "toggleMaximize" | "close"): Promise<void> {
  if (!isTauriRuntime) {
    toast.info("Window controls live in the desktop build", { description: "This is the browser preview." });
    return;
  }
  try {
    const { getCurrentWindow } = await import("@tauri-apps/api/window");
    const win = getCurrentWindow();
    if (action === "minimize") await win.minimize();
    else if (action === "toggleMaximize") await win.toggleMaximize();
    else await win.close();
  } catch (error) {
    toast.error("Window action failed", { description: error instanceof Error ? error.message : String(error) });
  }
}`,
  `import { runWindowAction } from "@/lib/bridge";
import { cn } from "@/lib/utils";

async function windowAction(action: "minimize" | "toggleMaximize" | "close"): Promise<void> {
  try {
    if (!runWindowAction(action)) {
      toast.info("Window controls live in the desktop build", { description: "This is the browser preview." });
    }
  } catch (error) {
    toast.error("Window action failed", { description: error instanceof Error ? error.message : String(error) });
  }
}`,
);

patch(
  "src/layout/Topbar.tsx",
  `    <header
      data-tauri-drag-region
      className="drag-region relative z-20 col-start-2 row-start-1`,
  `    <header
      className="drag-region relative z-20 col-start-2 row-start-1`,
);

patch(
  "src/layout/AppShell.tsx",
  `import { isTauriRuntime } from "@/lib/ipc";`,
  `import { isDesktopRuntime } from "@/lib/ipc";`,
);

patch(
  "src/layout/AppShell.tsx",
  `      // The desktop build binds these globally in Rust; the preview mirrors them locally.
      if (!isTauriRuntime) {`,
  `      // The Electron core binds these globally; the preview mirrors them locally.
      if (!isDesktopRuntime) {`,
);

patch(
  "src/schemas/index.ts",
  `export interface AppInfo {
  name: string;
  version: string;
  tauriVersion: string;
  platform: string;
  dbPath: string;
  dataDir: string;
  environment: "tauri" | "web-preview";
  simulatedAvailable: boolean;
}`,
  `export interface AppInfo {
  name: string;
  version: string;
  runtimeVersion: string;
  platform: string;
  dbPath: string;
  dataDir: string;
  environment: "electron" | "web-preview";
  simulatedAvailable: boolean;
}`,
);

patch(
  "src/lib/mock.ts",
  `        tauriVersion: "web-preview",`,
  `        runtimeVersion: "web-preview",`,
);

patch(
  "src/screens/SettingsScreen.tsx",
  'value={info?.environment === "web-preview" ? "Browser preview (mock bridge)" : `Tauri ${info?.tauriVersion ?? ""} · ${info?.platform ?? ""}`}',
  'value={info?.environment === "web-preview" ? "Browser preview (mock bridge)" : `Electron ${info?.runtimeVersion ?? ""} · ${info?.platform ?? ""}`}',
);

patch(
  "src/layout/CommandPalette.tsx",
  'bootstrap.data?.info.environment === "web-preview" ? "preview bridge" : "aimforge · tauri"',
  'bootstrap.data?.info.environment === "web-preview" ? "preview bridge" : "aimforge · electron"',
);

patch(
  "tools/dump-seed.ts",
  `const out = path.resolve(process.cwd(), "src-tauri/seed.json");
const bundle = {
  generatedAt: new Date().toISOString(),
  catalog: seedCatalog(),
  presets: seedPresets(),
  settings: seedSettings(),
  sessions: seedSessions(),
};

mkdirSync(path.dirname(out), { recursive: true });
writeFileSync(out, \`\${JSON.stringify(bundle, null, 2)}\\n\`, "utf8");

const builtin = bundle.presets.filter((p) => p.builtin).length;
console.log(
  \`seed.json: \${bundle.catalog.length} games Â· \${bundle.presets.length} presets (\${builtin} built-in) Â· \` +
    \`\${bundle.sessions.length} sessions (\${bundle.sessions.reduce((n, s) => n + s.logs.length, 0)} log lines) -> \${out}\`,
);`,
  `const outputs = [
  path.resolve(process.cwd(), "src-tauri/seed.json"),
  path.resolve(process.cwd(), "crates/aimforge-core/seed.json"),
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
  writeFileSync(out, \`\${JSON.stringify(bundle, null, 2)}\\n\`, "utf8");
}

const builtin = bundle.presets.filter((p) => p.builtin).length;
console.log(
  \`seed.json: \${bundle.catalog.length} games Â· \${bundle.presets.length} presets (\${builtin} built-in) Â· \` +
    \`\${bundle.sessions.length} sessions (\${bundle.sessions.reduce((n, s) => n + s.logs.length, 0)} log lines) -> \${outputs.join(", ")}\`,
);`,
);

for (const { file, oldText, newText } of patches) {
  const path = new URL(file, root);
  const source = readFileSync(path, "utf8");
  const first = source.indexOf(oldText);
  if (first < 0) {
    if (source.includes(newText)) {
      console.log(`already applied ${file}`);
      continue;
    }
    throw new Error(`${file}: old text not found:\n${oldText.slice(0, 160)}`);
  }
  if (source.indexOf(oldText, first + 1) >= 0) throw new Error(`${file}: old text matches more than once`);
  writeFileSync(path, source.replace(oldText, newText), "utf8");
  console.log(`patched ${file}`);
}
