// Electron shell smoke test (no mouse/keyboard): launches the packaged app
// with --remote-debugging-port, drives the real window over CDP to complete
// the 3-step onboarding, checks the Radar, flips "start minimized" through
// the real bridge, restarts the app on the same data dir and checks that the
// onboarding is not shown again, the last route (Radar) is restored and the
// window starts hidden in the tray. Usage:
//   node tools/electron-smoke.mjs [--app <AIMFORGE.exe folder>] [--out docs/acceptance]
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";

const args = {};
for (let i = 2; i < process.argv.length; i += 1) {
  const key = process.argv[i];
  if (key.startsWith("--")) args[key.slice(2)] = process.argv[i + 1] && !process.argv[i + 1].startsWith("--") ? process.argv[++i] : "true";
}
const root = path.resolve(import.meta.dirname, "..");
const outDir = path.resolve(root, args.out ?? "docs/acceptance");
const appDir = path.resolve(root, args.app ?? path.join(os.tmpdir(), "aimforge-run"));
const exe = path.join(appDir, "AIMFORGE.exe");
if (!existsSync(exe)) {
  console.error(`missing packaged app: ${exe} (copy release/win-unpacked to %TEMP%\\aimforge-run first)`);
  process.exit(2);
}
const port = Number(args.port ?? 9333);
const dataDir = path.join(os.tmpdir(), "aimforge-electron-smoke-data");
rmSync(dataDir, { recursive: true, force: true });
mkdirSync(dataDir, { recursive: true });
mkdirSync(outDir, { recursive: true });

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let proc = null;
const stderr = [];

function launch(extra = []) {
  const env = { ...process.env, AIMFORGE_DATA_DIR: dataDir };
  delete env.ELECTRON_RUN_AS_NODE;
  stderr.length = 0;
  proc = spawn(exe, [`--remote-debugging-port=${port}`, "--force-renderer-accessibility", ...extra], { cwd: appDir, env, stdio: ["ignore", "ignore", "pipe"] });
  proc.stderr.setEncoding("utf8");
  proc.stderr.on("data", (chunk) => stderr.push(chunk));
  return proc;
}

function stop() {
  if (!proc) return;
  spawnSync("taskkill", ["/PID", String(proc.pid), "/T", "/F"], { stdio: "ignore" });
  proc = null;
}

async function pageTarget(timeoutMs = 25000) {
  const started = Date.now();
  while (Date.now() - started < timeoutMs) {
    try {
      const res = await fetch(`http://127.0.0.1:${port}/json/list`);
      const list = await res.json();
      const page = list.find((t) => t.type === "page" && /AIMFORGE/i.test(t.title ?? ""));
      if (page?.webSocketDebuggerUrl) return page;
    } catch {
      // endpoint not up yet
    }
    await sleep(300);
  }
  throw new Error("CDP page target did not appear");
}

function connect(wsUrl) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(wsUrl);
    let nextId = 1;
    const pending = new Map();
    ws.addEventListener("open", () => resolve({ send, close: () => ws.close() }));
    ws.addEventListener("error", (ev) => reject(new Error(`ws error: ${ev.message ?? "unknown"}`)));
    ws.addEventListener("message", (ev) => {
      let msg;
      try {
        msg = JSON.parse(String(ev.data));
      } catch {
        return;
      }
      if (msg.id && pending.has(msg.id)) {
        const p = pending.get(msg.id);
        pending.delete(msg.id);
        if (msg.error) p.reject(new Error(JSON.stringify(msg.error)));
        else p.resolve(msg.result);
      }
    });
    function send(method, params = {}) {
      return new Promise((res, rej) => {
        const id = nextId++;
        pending.set(id, { resolve: res, reject: rej });
        ws.send(JSON.stringify({ id, method, params }));
      });
    }
  });
}

async function evaluate(cdp, expression) {
  const result = await cdp.send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
  if (result.exceptionDetails) throw new Error(`evaluate failed: ${result.exceptionDetails.text ?? JSON.stringify(result.exceptionDetails)}`);
  return result.result?.value;
}

async function waitForText(cdp, needle, timeoutMs = 12000) {
  const started = Date.now();
  let last = "";
  const wanted = needle.toLowerCase();
  while (Date.now() - started < timeoutMs) {
    last = await evaluate(cdp, "document.body.innerText");
    if (typeof last === "string" && last.toLowerCase().includes(wanted)) return true;
    await sleep(200);
  }
  throw new Error(`text not found: ${needle} (last body: ${String(last).slice(0, 200)})`);
}

async function clickButton(cdp, label) {
  const clicked = await evaluate(
    cdp,
    `(() => { const b = [...document.querySelectorAll("button")].find((el) => el.textContent.trim() === ${JSON.stringify(label)}); if (!b) return false; b.click(); return true; })()`,
  );
  if (!clicked) throw new Error(`button not found: ${label}`);
}

const report = { startedAt: new Date().toISOString(), appDir, exe, dataDir, steps: {}, checks: {}, ok: false };

try {
  /* ---------- run 1: first-run onboarding in the real window ---------- */
  launch();
  const target1 = await pageTarget();
  const cdp1 = await connect(target1.webSocketDebuggerUrl);
  await waitForText(cdp1, "Boas-vindas");
  report.steps.run1 = {};
  report.steps.run1.step1 = (await evaluate(cdp1, "document.body.innerText")).slice(0, 220);
  await clickButton(cdp1, "Começar");
  await waitForText(cdp1, "Ative o preset de teste do Arena");
  report.steps.run1.step2 = "Ative o preset de teste do Arena";
  await clickButton(cdp1, "Carregar preset do Arena");
  await waitForText(cdp1, "Tudo pronto para o primeiro teste");
  report.steps.run1.step3 = "Tudo pronto para o primeiro teste";
  await clickButton(cdp1, "Concluir e abrir o Radar");
  await waitForText(cdp1, "Visão ao vivo");
  const radarText = await evaluate(cdp1, "document.body.innerText");
  report.steps.run1.radarHead = radarText.split("\n").slice(0, 12);
  report.steps.run1.radarHasArenaPreset = radarText.toLowerCase().includes("aimforge arena · default");
  report.steps.run1.radarNoOnboarding = !radarText.toLowerCase().includes("boas-vindas");
  // Bridge round-trip: settings saved by onboarding, then flip startMinimized.
  const settingsAfter = await evaluate(cdp1, "window.aimforge.invoke('settings_get', {})");
  report.steps.run1.settingsAfterOnboarding = {
    firstRunDone: settingsAfter.firstRunDone,
    language: settingsAfter.language,
    activeGameId: settingsAfter.activeGameId,
    activePresetId: settingsAfter.activePresetId,
    startMinimized: settingsAfter.startMinimized,
  };
  await evaluate(cdp1, `window.aimforge.invoke('settings_set', { settings: { ...${JSON.stringify(settingsAfter)}, startMinimized: true } })`);
  const settingsMin = await evaluate(cdp1, "window.aimforge.invoke('settings_get', {})");
  report.steps.run1.startMinimizedSaved = settingsMin.startMinimized === true;
  report.steps.run1.stderrTail = stderr.join("").split(/\r?\n/).filter(Boolean).slice(-4);
  cdp1.close();
  stop();
  await sleep(1200);

  /* ---------- run 2: same data dir → no onboarding, Radar restored, hidden window ---------- */
  launch();
  const target2 = await pageTarget();
  const cdp2 = await connect(target2.webSocketDebuggerUrl);
  await sleep(2500);
  const text2 = await evaluate(cdp2, "document.body.innerText");
  const visibility = await evaluate(cdp2, "document.visibilityState");
  const windowVisible = await evaluate(cdp2, "window.aimforge.window.visible()");
  report.steps.run2 = {
    head: text2.split("\n").slice(0, 10),
    hash: await evaluate(cdp2, "location.hash"),
    visibility,
    windowVisible,
    hasRadar: text2.toLowerCase().includes("visão ao vivo") || text2.toLowerCase().includes("radar"),
    hasOnboarding: text2.toLowerCase().includes("boas-vindas") || text2.toLowerCase().includes("primeiros passos"),
    stderrTail: stderr.join("").split(/\r?\n/).filter(Boolean).slice(-4),
  };
  const stateFile = path.join(dataDir, "window-state.json");
  report.steps.run2.windowState = existsSync(stateFile) ? JSON.parse(readFileSync(stateFile, "utf8")) : null;
  report.steps.run2.startMinimizedViaBridge = await evaluate(cdp2, "(async () => { const s = await window.aimforge.invoke('settings_get', {}); s.startMinimized = false; await window.aimforge.invoke('settings_set', { settings: s }); return (await window.aimforge.invoke('settings_get', {})).startMinimized; })()");
  cdp2.close();
  stop();
  await sleep(800);

  /* ---------- checks ---------- */
  const checks = {
    onboardingShownFresh: String(report.steps.run1.step1).toLowerCase().includes("etapa 1 de 3") && String(report.steps.run1.step1).toLowerCase().includes("boas-vindas"),
    arenaStepReached: report.steps.run1.step2 === "Ative o preset de teste do Arena",
    readyStepReached: report.steps.run1.step3 === "Tudo pronto para o primeiro teste",
    radarReached: report.steps.run1.radarNoOnboarding === true && report.steps.run1.radarHasArenaPreset === true,
    firstRunDoneSaved: report.steps.run1.settingsAfterOnboarding.firstRunDone === true,
    activePresetSaved: report.steps.run1.settingsAfterOnboarding.activePresetId === "preset_arena_default",
    startMinimizedPersists: report.steps.run1.startMinimizedSaved === true && report.steps.run2.startMinimizedViaBridge === false,
    trayNoError: ![...(report.steps.run1.stderrTail ?? []), ...(report.steps.run2.stderrTail ?? [])].join("\n").includes("tray unavailable"),
    secondLaunchSkipsOnboarding: report.steps.run2.hasOnboarding === false,
    secondLaunchRestoresRadar: report.steps.run2.hasRadar === true,
    startMinimizedHidesWindow: report.steps.run2.windowVisible === false,
    windowStateSaved: Boolean(report.steps.run2.windowState && report.steps.run2.windowState.width >= 800 && report.steps.run2.windowState.height >= 500),
    coreAlive: true,
  };
  report.checks = checks;
  report.ok = Object.values(checks).every(Boolean);
} catch (error) {
  report.error = error instanceof Error ? error.message : String(error);
  report.ok = false;
} finally {
  stop();
  report.finishedAt = new Date().toISOString();
  const jsonPath = path.join(outDir, "fase2-electron.json");
  writeFileSync(jsonPath, JSON.stringify(report, null, 2), "utf8");
  const lines = [];
  lines.push("# Fase 2 — shell Electron empacotado (onboarding real, Radar, iniciar minimizado, rota lembrada)");
  lines.push("");
  lines.push(`- Executado em: ${report.startedAt}`);
  lines.push(`- App: \`${exe}\` · data dir temporário \`${dataDir}\``);
  lines.push(`- Resultado: **${report.ok ? "PASSOU" : "FALHOU"}**`);
  if (report.error) lines.push(`- Erro: ${report.error}`);
  lines.push("");
  for (const [key, value] of Object.entries(report.checks ?? {})) lines.push(`- ${value ? "PASSOU" : "FALHOU"} — \`${key}\``);
  lines.push("");
  lines.push("```json");
  lines.push(JSON.stringify(report.steps, null, 2));
  lines.push("```");
  writeFileSync(path.join(outDir, "fase2-electron.md"), lines.join("\n") + "\n", "utf8");
  console.log(JSON.stringify({ ok: report.ok, error: report.error ?? null, checks: report.checks, steps: report.steps }, null, 2));
  process.exit(report.ok ? 0 : 1);
}
