// End-to-end acceptance for Phase 2 (core side): drives aimforge-core over
// JSON-RPC with a fresh data dir against the real aimforge-arena.exe process.
// Covers: first-run flags + pt-BR language, locale switch, add-game with
// process/module/build, 3x signature repair (same address), attach/start/stop,
// session recording and persistence across a core restart. Usage:
//   node tools/acceptance-fase2.mjs [--seconds 3] [--core <exe>] [--arena <exe>] [--out docs/acceptance]
import { spawn } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import readline from "node:readline";

const args = {};
for (let i = 2; i < process.argv.length; i += 1) {
  const key = process.argv[i];
  if (key.startsWith("--")) {
    args[key.slice(2)] = process.argv[i + 1] && !process.argv[i + 1].startsWith("--") ? process.argv[++i] : "true";
  }
}
const root = path.resolve(import.meta.dirname, "..");
const seconds = Number(args.seconds ?? 3);
const outDir = path.resolve(root, args.out ?? "docs/acceptance");
const coreSource = path.resolve(root, args.core ?? "crates/aimforge-core/target/release/aimforge-core.exe");
const arenaSource = path.resolve(root, args.arena ?? "crates/aimforge-arena/target/release/aimforge-arena.exe");
for (const [label, file] of [["core", coreSource], ["arena", arenaSource]]) {
  if (!existsSync(file)) {
    console.error(`missing ${label} binary: ${file}`);
    process.exit(2);
  }
}
const stamp = new Date().toISOString().replace(/[:.]/g, "-");
const runDir = path.join(os.tmpdir(), `aimforge-acceptance2-${stamp}`);
const dataDir = path.join(runDir, "data");
mkdirSync(dataDir, { recursive: true });
const coreExe = path.join(runDir, "aimforge-core.exe");
const arenaExe = path.join(runDir, "aimforge-arena.exe");
copyFileSync(coreSource, coreExe);
copyFileSync(arenaSource, arenaExe);
mkdirSync(outDir, { recursive: true });

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/* ---------------- arena ---------------- */
const arenaLog = [];
const arena = spawn(arenaExe, ["--auto-exit-ms", String((seconds + 45) * 1000)], { cwd: runDir, stdio: ["ignore", "pipe", "pipe"] });
arena.stdout.setEncoding("utf8");
arena.stderr.setEncoding("utf8");
arena.stdout.on("data", (chunk) => arenaLog.push(...chunk.split(/\r?\n/).filter(Boolean)));
arena.stderr.on("data", (chunk) => arenaLog.push(...chunk.split(/\r?\n/).filter(Boolean).map((l) => `[stderr] ${l}`)));
let arenaExited = false;
arena.on("exit", (code, signal) => {
  arenaExited = true;
  arenaLog.push(`[exit] code=${code} signal=${signal ?? "none"}`);
});
const arenaReady = await new Promise((resolve) => {
  const started = Date.now();
  const timer = setInterval(() => {
    if (arenaLog.some((line) => line.includes("[aimforge-arena] ready"))) {
      clearInterval(timer);
      resolve(true);
    } else if (arenaExited || Date.now() - started > 15000) {
      clearInterval(timer);
      resolve(false);
    }
  }, 50);
});
if (!arenaReady) {
  console.error("arena did not become ready:", arenaLog.join("\n"));
  arena.kill();
  process.exit(1);
}
await sleep(250);

/* ---------------- core JSON-RPC client factory ---------------- */
function spawnCore() {
  const proc = spawn(coreExe, ["--data-dir", dataDir], { cwd: runDir, stdio: ["pipe", "pipe", "pipe"] });
  const stderr = [];
  proc.stderr.setEncoding("utf8");
  proc.stderr.on("data", (chunk) => stderr.push(chunk));
  const pending = new Map();
  let nextId = 1;
  const events = [];
  let exitCode = null;
  readline.createInterface({ input: proc.stdout }).on("line", (line) => {
    let message;
    try {
      message = JSON.parse(line);
    } catch {
      stderr.push(`[non-json] ${line}\n`);
      return;
    }
    if (message.method === "event") {
      events.push(message.params);
      return;
    }
    const entry = pending.get(message.id);
    if (!entry) return;
    pending.delete(message.id);
    if (message.error !== undefined) entry.reject(new Error(String(message.error)));
    else entry.resolve(message.result);
  });
  proc.on("exit", (code) => {
    exitCode = code;
    for (const entry of pending.values()) entry.reject(new Error("core exited"));
    pending.clear();
  });
  const call = (method, params = {}, timeoutMs = 20000) =>
    new Promise((resolve, reject) => {
      const id = nextId++;
      const timer = setTimeout(() => {
        pending.delete(id);
        reject(new Error(`timeout calling ${method}`));
      }, timeoutMs);
      pending.set(id, {
        resolve: (value) => {
          clearTimeout(timer);
          resolve(value);
        },
        reject: (error) => {
          clearTimeout(timer);
          reject(error);
        },
      });
      proc.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n");
    });
  const close = async () => {
    try {
      proc.stdin.end();
    } catch {}
    const started = Date.now();
    while (exitCode === null && Date.now() - started < 3000) await sleep(50);
    if (exitCode === null) proc.kill();
  };
  return { proc, call, close, events, stderr, get exitCode() { return exitCode; } };
}

const report = {
  startedAt: new Date().toISOString(),
  arena: { exe: arenaSource, log: arenaLog },
  core: { exe: coreSource, dataDir },
  steps: {},
  samples: [],
  checks: {},
  ok: false,
};

const core1 = spawnCore();
let core2 = null;

try {
  /* 1. fresh data dir: seeded state for first run */
  const bootstrap = await core1.call("bootstrap");
  report.steps.fresh = {
    games: bootstrap.catalog?.length ?? 0,
    presets: bootstrap.presets?.length ?? 0,
    hasArena: bootstrap.catalog?.some((entry) => entry.id === "arena") ?? false,
    arenaPreset: bootstrap.presets?.some((preset) => preset.id === "preset_arena_default") ?? false,
    firstRunDone: bootstrap.settings?.firstRunDone,
    language: bootstrap.settings?.language,
    environment: bootstrap.info?.environment,
  };
  const settings = await core1.call("settings_get");
  report.steps.settingsDefaults = {
    language: settings.language,
    startMinimized: settings.startMinimized,
    holdAim: settings.hotkeys?.holdAim ?? null,
    overlayToggle: settings.hotkeys?.overlayToggle ?? null,
    defaultSink: settings.defaultSink,
  };

  /* 2. onboarding completion + locale switch round trip */
  settings.firstRunDone = true;
  settings.onboardedAt = new Date().toISOString();
  settings.activeGameId = "arena";
  settings.activePresetId = "preset_arena_default";
  settings.language = "en";
  await core1.call("settings_set", { settings });
  const afterOnboarding = await core1.call("settings_get");
  report.steps.localeSwitch = { firstRunDone: afterOnboarding.firstRunDone, language: afterOnboarding.language, activePresetId: afterOnboarding.activePresetId };
  afterOnboarding.language = "pt-BR";
  afterOnboarding.startMinimized = true;
  await core1.call("settings_set", { settings: afterOnboarding });
  const afterEnglish = await core1.call("settings_get");
  report.steps.startMinimizedOn = { language: afterEnglish.language, startMinimized: afterEnglish.startMinimized };
  afterEnglish.startMinimized = false;
  // Automation: continuous aiming on the real SendInput sink for the short run.
  afterEnglish.globalHotkeysEnabled = false;
  afterEnglish.hotkeys = { ...afterEnglish.hotkeys, holdAim: "" };
  afterEnglish.defaultSink = "sendinput";
  afterEnglish.defaultPort = "";
  await core1.call("settings_set", { settings: afterEnglish });

  /* 3. add game with process/module/build (draft preset) */
  const added = await core1.call("catalog_add_game", {
    request: { name: "Arena Custom", process: "arena-custom.exe", module: "arena-custom.exe", provider: "mem", build: "  2.4.1-beta  " },
  });
  report.steps.addGame = {
    catalogId: added.catalog?.id,
    catalogBuild: added.catalog?.build,
    presetId: added.preset?.id,
    presetBuild: added.preset?.build,
    signatureHealth: added.catalog?.signatureHealth,
    presetCount: added.catalog?.presetCount,
    hasEmptySigset: Array.isArray(added.preset?.sigset) && added.preset.sigset.length === 0,
  };

  /* 4. signature repair: 3 consecutive scans of the arena module must resolve to the same address */
  const presets = await core1.call("preset_list");
  const arenaPreset = presets.find((preset) => preset.id === "preset_arena_default");
  if (!arenaPreset) throw new Error("preset_arena_default missing");
  const sig = arenaPreset.sigset[0];
  // "Reparar assinatura" re-scans the pattern in the form 3x against the same
  // module and accepts it only when every read resolves to one address. Use
  // the second arena anchor so the repair pass is independent of the first.
  const repairSig = arenaPreset.sigset[1] ?? arenaPreset.sigset[0];
  const repairReads = [];
  for (let i = 0; i < 3; i += 1) {
    const scan = await core1.call("signature_test", {
      request: {
        process: arenaPreset.process,
        module: arenaPreset.module,
        pattern: repairSig.pattern,
        kind: repairSig.kind,
        xrefOffset: repairSig.xrefOffset,
        addend: repairSig.addend,
      },
    });
    repairReads.push({ ok: scan.ok, matchCount: scan.matchCount, resolvedHex: scan.resolvedHex ?? null, tookMs: scan.tookMs, error: scan.error ?? null });
    await sleep(120);
  }
  report.steps.repair = { pattern: repairSig.pattern, reads: repairReads };
  // And the native arena anchors (direct) x3 for completeness.
  const nativeReads = [];
  for (let i = 0; i < 3; i += 1) {
    const scan = await core1.call("signature_test", {
      request: { process: arenaPreset.process, module: arenaPreset.module, pattern: sig.pattern, kind: sig.kind, xrefOffset: sig.xrefOffset, addend: sig.addend },
    });
    nativeReads.push({ ok: scan.ok, matchCount: scan.matchCount, resolvedHex: scan.resolvedHex ?? null, error: scan.error ?? null });
    await sleep(80);
  }
  report.steps.nativeRepair = { pattern: sig.pattern, reads: nativeReads };

  /* 5. attach + short run + stop */
  const attach = await core1.call("attach_game", { gameId: "arena" });
  report.steps.attach = { ok: attach.ok, verifyOk: attach.verify?.ok ?? null, firstFault: attach.verify?.firstFault ?? null };
  let start = null;
  let stop = null;
  let finalTelemetry = null;
  if (attach.ok) {
    start = await core1.call("engine_start", { presetId: "preset_arena_default" });
    report.steps.start = { ok: start.ok, error: start.error ?? null, sessionId: start.session?.id ?? null };
    if (start.ok) {
      const deadline = Date.now() + seconds * 1000;
      let lastTick = -1;
      while (Date.now() < deadline) {
        const telemetry = await core1.call("engine_telemetry");
        if (telemetry.tick !== lastTick) {
          lastTick = telemetry.tick;
          report.samples.push({
            tick: telemetry.tick,
            running: telemetry.running,
            targets: telemetry.targets.length,
            boxes: telemetry.targets.filter((t) => t.box).length,
            tickHz: Number((telemetry.tickHz ?? 0).toFixed(1)),
            readErrors: telemetry.readErrors,
            sentPackets: telemetry.sentPackets,
          });
        }
        await sleep(120);
      }
      stop = await core1.call("engine_stop");
      finalTelemetry = lastTick >= 0 ? await core1.call("engine_telemetry") : null;
      report.steps.stop = { ok: stop.ok, error: stop.error ?? null, status: stop.status?.status };
    }
  }
  const sessions = await core1.call("session_list");
  const session = sessions.find((entry) => entry.id === start?.session?.id) ?? sessions[0] ?? null;
  report.steps.session = session
    ? { id: session.id, presetName: session.presetName, status: session.status, targetLocks: session.targetLocks, durationMs: session.durationMs }
    : null;

  /* 6. persistence across a core restart (same data dir) */
  await core1.close();
  core2 = spawnCore();
  const bootstrap2 = await core2.call("bootstrap");
  const settings2 = await core2.call("settings_get");
  const presets2 = await core2.call("preset_list");
  const sessions2 = await core2.call("session_list");
  report.steps.persisted = {
    firstRunDone: settings2.firstRunDone,
    language: settings2.language,
    activePresetId: settings2.activePresetId,
    startMinimized: settings2.startMinimized,
    catalogHasCustom: bootstrap2.catalog?.some((entry) => entry.id === added.catalog?.id) ?? false,
    presetHasCustomDraft: presets2.some((preset) => preset.id === added.preset?.id),
    sessionPresent: session ? sessions2.some((entry) => entry.id === session.id) : false,
  };

  /* ---------------- checks ---------------- */
  const activeSamples = report.samples.filter((s) => s.tick >= 2);
  const tickHzMedian = activeSamples.length ? activeSamples.map((s) => s.tickHz).sort((a, b) => a - b)[Math.floor(activeSamples.length / 2)] : 0;
  const maxReadErrors = activeSamples.reduce((max, s) => Math.max(max, s.readErrors), 0);
  const repairAddresses = report.steps.repair.reads.map((read) => read.resolvedHex);
  const nativeAddresses = report.steps.nativeRepair.reads.map((read) => read.resolvedHex);
  const checks = {
    arenaReady: true,
    seedsFresh: report.steps.fresh.games === 7 && report.steps.fresh.presets === 8 && report.steps.fresh.hasArena && report.steps.fresh.arenaPreset,
    firstRunFlagFresh: report.steps.fresh.firstRunDone === false,
    languageDefaultPtBr: report.steps.fresh.language === "pt-BR",
    startMinimizedDefaultFalse: report.steps.settingsDefaults.startMinimized === false,
    holdAimAndOverlayDefaults: report.steps.settingsDefaults.holdAim === "mouse5" && report.steps.settingsDefaults.overlayToggle === "F9",
    onboardingFlagPersists: report.steps.localeSwitch.firstRunDone === true && report.steps.localeSwitch.activePresetId === "preset_arena_default",
    languageSwitchesToEn: report.steps.localeSwitch.language === "en",
    languageSwitchesBackToPtBr: report.steps.startMinimizedOn.language === "pt-BR",
    startMinimizedPersists: report.steps.startMinimizedOn.startMinimized === true,
    addGameWithBuild: report.steps.addGame.catalogBuild === "2.4.1-beta" && report.steps.addGame.presetBuild === "2.4.1-beta" && report.steps.addGame.presetCount === 1 && report.steps.addGame.hasEmptySigset,
    repairStable3x: report.steps.repair.reads.length === 3 && report.steps.repair.reads.every((read) => read.ok) && new Set(repairAddresses).size === 1 && Boolean(repairAddresses[0]),
    nativeRepairStable3x: report.steps.nativeRepair.reads.every((read) => read.ok) && new Set(nativeAddresses).size === 1 && Boolean(nativeAddresses[0]),
    attachOk: report.steps.attach.ok === true && report.steps.attach.verifyOk === true,
    startOk: report.steps.start?.ok === true,
    telemetryFlowing: activeSamples.length >= 5 && activeSamples.every((s) => s.targets >= 5 && s.boxes >= 1),
    readErrorsZero: activeSamples.length >= 5 && maxReadErrors === 0,
    tickRate: tickHzMedian >= 45,
    stopOk: report.steps.stop?.ok === true,
    sessionRecorded: Boolean(report.steps.session) && report.steps.session.status === "completed",
    persistedAcrossRestart:
      report.steps.persisted.firstRunDone === true &&
      report.steps.persisted.language === "pt-BR" &&
      report.steps.persisted.activePresetId === "preset_arena_default" &&
      report.steps.persisted.startMinimized === false &&
      report.steps.persisted.catalogHasCustom === true &&
      report.steps.persisted.presetHasCustomDraft === true &&
      report.steps.persisted.sessionPresent === true,
    coreAliveOnRestart: core2.exitCode === null,
  };
  report.checks = checks;
  report.metrics = {
    samples: activeSamples.length,
    tickHzMedian: Number(tickHzMedian.toFixed(1)),
    maxReadErrors,
    finalSentPackets: finalTelemetry?.sentPackets ?? 0,
    repairAddress: repairAddresses[0] ?? null,
    nativeAddress: nativeAddresses[0] ?? null,
  };
  report.ok = Object.values(checks).every(Boolean);
} catch (error) {
  report.error = error instanceof Error ? error.message : String(error);
  report.ok = false;
} finally {
  try {
    await core1.close();
  } catch {}
  if (core2) {
    try {
      await core2.close();
    } catch {}
  }
  if (!arenaExited) arena.kill();
  await sleep(200);
  report.finishedAt = new Date().toISOString();
  report.coreStderr = (core1.stderr.join("") + (core2?.stderr.join("") ?? "")).slice(-4000);
  report.arenaLog = arenaLog.slice(-30);
  const jsonPath = path.join(outDir, "fase2-core.json");
  writeFileSync(jsonPath, JSON.stringify(report, null, 2), "utf8");

  const lines = [];
  lines.push("# Fase 2 — evidência de aceitação (núcleo): primeira execução, add game, reparo 3x, persistência");
  lines.push("");
  lines.push(`- Executado em: ${report.startedAt}`);
  lines.push(`- Binários: \`${path.relative(root, arenaSource)}\`, \`${path.relative(root, coreSource)}\` (copiados para \`%TEMP%\` antes de rodar)`);
  lines.push(`- Resultado: **${report.ok ? "PASSOU" : "FALHOU"}**`);
  if (report.error) lines.push(`- Erro: ${report.error}`);
  lines.push("");
  lines.push("## Passos observados");
  lines.push("");
  lines.push("```json");
  lines.push(JSON.stringify({ fresh: report.steps.fresh, settingsDefaults: report.steps.settingsDefaults, localeSwitch: report.steps.localeSwitch, startMinimizedOn: report.steps.startMinimizedOn, addGame: report.steps.addGame, repair: report.steps.repair, nativeRepair: report.steps.nativeRepair, attach: report.steps.attach, start: report.steps.start, stop: report.steps.stop, session: report.steps.session, persisted: report.steps.persisted }, null, 2));
  lines.push("```");
  lines.push("");
  if (report.checks) {
    lines.push("## Checagens");
    lines.push("");
    for (const [key, value] of Object.entries(report.checks)) lines.push(`- ${value ? "PASSOU" : "FALHOU"} — \`${key}\``);
    lines.push("");
  }
  if (report.metrics) {
    lines.push("## Métricas");
    lines.push("");
    for (const [key, value] of Object.entries(report.metrics)) lines.push(`- \`${key}\`: ${value}`);
    lines.push("");
  }
  lines.push(`Relatório completo: [fase2-core.json](<${path.relative(root, jsonPath).replace(/\\/g, "/")}>)`);
  writeFileSync(path.join(outDir, "fase2-core.md"), lines.join("\n") + "\n", "utf8");
  console.log(JSON.stringify({ ok: report.ok, error: report.error ?? null, checks: report.checks, metrics: report.metrics }, null, 2));
  if (!report.ok) console.error("report:", jsonPath);
  process.exit(report.ok ? 0 : 1);
}
