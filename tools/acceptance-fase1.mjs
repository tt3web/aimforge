// End-to-end acceptance for Phase 1: drives aimforge-core over JSON-RPC
// against the real aimforge-arena.exe process (real OpenProcess /
// ReadProcessMemory / SendInput), collects telemetry and writes an evidence
// report. Usage:
//   node tools/acceptance-fase1.mjs [--seconds 6] [--core <exe>] [--arena <exe>] [--out docs/acceptance]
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
const seconds = Number(args.seconds ?? 6);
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
const runDir = path.join(os.tmpdir(), `aimforge-acceptance-${stamp}`);
const dataDir = path.join(runDir, "data");
mkdirSync(dataDir, { recursive: true });
// Workspace binaries can carry a Low integrity label; copies under %TEMP%
// avoid the GUI/OpenProcess problems described in README.md.
const coreExe = path.join(runDir, "aimforge-core.exe");
const arenaExe = path.join(runDir, "aimforge-arena.exe");
copyFileSync(coreSource, coreExe);
copyFileSync(arenaSource, arenaExe);
mkdirSync(outDir, { recursive: true });

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/* ---------------- arena ---------------- */
const arenaLog = [];
const arena = spawn(arenaExe, ["--auto-exit-ms", String((seconds + 10) * 1000)], {
  cwd: runDir,
  stdio: ["ignore", "pipe", "pipe"],
});
arena.stdout.setEncoding("utf8");
arena.stderr.setEncoding("utf8");
arena.stdout.on("data", (chunk) => arenaLog.push(...chunk.split(/\r?\n/).filter(Boolean)));
arena.stderr.on("data", (chunk) => arenaLog.push(...chunk.split(/\r?\n/).filter(Boolean).map((l) => `[stderr] ${l}`)));
let arenaExited = false;
const arenaSpawnedAt = Date.now();
arena.on("exit", (code, signal) => {
  arenaExited = true;
  arenaLog.push(`[exit] code=${code} signal=${signal ?? "none"} after=${Date.now() - arenaSpawnedAt}ms`);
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
await sleep(300);

/* ---------------- core JSON-RPC ---------------- */
const core = spawn(coreExe, ["--data-dir", dataDir], { cwd: runDir, stdio: ["pipe", "pipe", "pipe"] });
core.stderr.setEncoding("utf8");
const coreStderr = [];
core.stderr.on("data", (chunk) => coreStderr.push(chunk));
const pending = new Map();
let nextId = 1;
const events = [];
readline.createInterface({ input: core.stdout }).on("line", (line) => {
  let message;
  try {
    message = JSON.parse(line);
  } catch {
    coreStderr.push(`[non-json] ${line}\n`);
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
let coreExit = null;
core.on("exit", (code) => {
  coreExit = code;
  for (const entry of pending.values()) entry.reject(new Error("core exited"));
  pending.clear();
});
function call(method, params = {}, timeoutMs = 20000) {
  return new Promise((resolve, reject) => {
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
    core.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n");
  });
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

try {
  const bootstrap = await call("bootstrap");
  report.steps.bootstrap = {
    games: bootstrap.catalog?.length,
    presets: bootstrap.presets?.length,
    arenaPreset: bootstrap.presets?.some((p) => p.id === "preset_arena_default") ?? false,
  };
  const settings = await call("settings_get");
  report.steps.settingsBefore = settings.hotkeys;
  // Automated run: disable the global hotkey gate (continuous aiming) and
  // force the real SendInput sink so the arena camera must react to input.
  settings.globalHotkeysEnabled = false;
  settings.hotkeys.holdAim = "";
  settings.defaultSink = "sendinput";
  settings.defaultPort = "";
  const saved = await call("settings_set", { settings });
  report.steps.settingsAfter = saved.hotkeys;

  const catalog = await call("catalog_list");
  const presets = await call("preset_list");
  const arenaEntry = catalog.find((entry) => entry.id === "arena");
  const arenaPreset = presets.find((preset) => preset.id === "preset_arena_default");
  if (!arenaEntry) throw new Error("arena catalog entry missing");
  if (!arenaPreset) throw new Error("preset_arena_default missing");
  report.steps.catalog = { entry: arenaEntry, preset: { id: arenaPreset.id, process: arenaPreset.process, sink: arenaPreset.output.sink, hz: arenaPreset.output.hz, aim: arenaPreset.aim } };

  const attach = await call("attach_game", { gameId: "arena" });
  report.steps.attach = {
    ok: attach.ok,
    verifyOk: attach.verify?.ok ?? null,
    firstFault: attach.verify?.firstFault ?? null,
    signatures: attach.verify?.signatures?.map((s) => ({ id: s.id, ok: s.ok, address: s.addressHex })) ?? [],
    process: attach.verify?.process ?? null,
    chains: attach.verify?.chains ?? [],
  };
  if (!attach.ok) throw new Error(`attach failed: ${attach.verify?.firstFault ?? "unknown"}`);

  const start = await call("engine_start", { presetId: "preset_arena_default" });
  report.steps.start = { ok: start.ok, error: start.error ?? null, status: start.status?.status, sessionId: start.session?.id ?? null };
  if (!start.ok) throw new Error(`engine_start failed: ${start.error ?? "unknown"}`);

  const deadline = Date.now() + seconds * 1000;
  let lastTelemetry = null;
  let lastTick = -1;
  while (Date.now() < deadline) {
    const telemetry = await call("engine_telemetry");
    if (telemetry.tick !== lastTick) {
      lastTick = telemetry.tick;
      lastTelemetry = telemetry;
      const locked = telemetry.targets.find((t) => t.index === telemetry.targetIndex) ?? null;
      report.samples.push({
        at: Date.now() - (deadline - seconds * 1000),
        tick: telemetry.tick,
        running: telemetry.running,
        status: telemetry.status,
        targets: telemetry.targets.length,
        boxes: telemetry.targets.filter((t) => t.box).length,
        locked: telemetry.targetIndex,
        lockedX: locked ? Number(locked.x.toFixed(2)) : null,
        lockedY: locked ? Number(locked.y.toFixed(2)) : null,
        lockedDist: locked ? Number(Math.hypot(locked.x, locked.y).toFixed(2)) : null,
        lockedBox: locked?.box ?? null,
        moveDx: Number(telemetry.moveDx.toFixed(2)),
        moveDy: Number(telemetry.moveDy.toFixed(2)),
        sentPackets: telemetry.sentPackets,
        readErrors: telemetry.readErrors,
        signaturesOk: telemetry.signaturesOk,
        signaturesTotal: telemetry.signaturesTotal,
        tickHz: Number((telemetry.tickHz ?? 0).toFixed(1)),
        p95TickMs: Number((telemetry.p95TickMs ?? 0).toFixed(2)),
      });
    }
    await sleep(120);
  }

  report.steps.arenaExitedDuringSampling = arenaExited;
  report.steps.arenaLogDuringSampling = arenaLog.slice(-10);
  const stop = await call("engine_stop");
  report.steps.stop = { ok: stop.ok, error: stop.error ?? null, status: stop.status?.status };
  report.finalTelemetry = lastTelemetry
    ? {
        running: lastTelemetry.running,
        tick: lastTelemetry.tick,
        sentPackets: lastTelemetry.sentPackets,
        readErrors: lastTelemetry.readErrors,
        tickHz: lastTelemetry.tickHz,
        signaturesOk: lastTelemetry.signaturesOk,
        signaturesTotal: lastTelemetry.signaturesTotal,
      }
    : null;

  /* ---------------- checks ---------------- */
  const samples = report.samples;
  // The very first poll can catch the telemetry placeholder (tick 0, no
  // targets) before the worker's first tick; only active ticks are evaluated.
  const activeSamples = samples.filter((s) => s.tick >= 2);
  const lockedSamples = activeSamples.filter((s) => s.locked !== null && s.locked !== undefined && s.lockedDist !== null);
  const withBoxes = activeSamples.filter((s) => s.boxes > 0);
  const lockedWithBox = lockedSamples.filter((s) => s.lockedBox);
  const initial = lockedSamples[0]?.lockedDist ?? null;
  const final = lockedSamples[lockedSamples.length - 1]?.lockedDist ?? null;
  const minDist = lockedSamples.reduce((min, s) => Math.min(min, s.lockedDist), Infinity);
  const maxDist = lockedSamples.reduce((max, s) => Math.max(max, s.lockedDist), 0);
  const movedSamples = activeSamples.filter((s) => s.moveDx !== 0 || s.moveDy !== 0).length;
  const totalSent = report.finalTelemetry?.sentPackets ?? 0;
  const maxReadErrors = activeSamples.reduce((max, s) => Math.max(max, s.readErrors), 0);
  const sigOk = report.steps.attach.signatures.filter((s) => s.ok).length;
  const sigTotal = report.steps.attach.signatures.length;
  const tickHzMedian = activeSamples.length ? activeSamples.map((s) => s.tickHz).sort((a, b) => a - b)[Math.floor(activeSamples.length / 2)] : 0;
  const checks = {
    arenaReady: true,
    attachOk: report.steps.attach.ok === true,
    verifyOk: report.steps.attach.verifyOk === true,
    signaturesAllOk: sigTotal === 3 && sigOk === 3,
    startOk: report.steps.start.ok === true,
    samples: activeSamples.length >= 10,
    targetsPresent: activeSamples.length >= 10 && activeSamples.every((s) => s.targets >= 5),
    boxesPresent: withBoxes.length >= Math.ceil(activeSamples.length * 0.5),
    lockedTargetPresent: lockedSamples.length >= Math.ceil(activeSamples.length * 0.5),
    lockedHasBox: lockedWithBox.length >= 1,
    sentPackets: totalSent >= 10,
    movedSamples: movedSamples >= 5,
    readErrorsZero: maxReadErrors === 0,
    // End-to-end proof: the aim output reaches the arena camera (SendInput →
    // mouse delta → yaw/pitch → new view matrix) and a target actually lands
    // near the crosshair (min distance ≤ 6 px, with targets starting far away).
    converged: Number.isFinite(minDist) && minDist <= 6 && maxDist >= 20,
    tickRate: tickHzMedian >= 45,
    stopOk: report.steps.stop.ok === true,
    coreAlive: coreExit === null,
  };
  report.checks = checks;
  report.metrics = {
    samples: activeSamples.length,
    lockedSamples: lockedSamples.length,
    initialLockedDist: initial,
    finalLockedDist: final,
    minLockedDist: Number.isFinite(minDist) ? Number(minDist.toFixed(2)) : null,
    maxLockedDist: Number(maxDist.toFixed(2)),
    movedSamples,
    sentPackets: totalSent,
    tickHzMedian: Number(tickHzMedian.toFixed(1)),
    p95TickMsMax: activeSamples.reduce((max, s) => Math.max(max, s.p95TickMs), 0),
    maxReadErrors,
  };
  report.ok = Object.values(checks).every(Boolean);
} catch (error) {
  report.error = error instanceof Error ? error.message : String(error);
  report.ok = false;
} finally {
  try {
    core.stdin.end();
  } catch {}
  await sleep(400);
  if (coreExit === null) core.kill();
  if (!arenaExited) arena.kill();
  await sleep(200);
  report.finishedAt = new Date().toISOString();
  report.coreStderr = coreStderr.join("").slice(-4000);
  report.arenaLog = arenaLog.slice(-40);
  const jsonPath = path.join(outDir, "fase1-arena.json");
  writeFileSync(jsonPath, JSON.stringify(report, null, 2), "utf8");

  const lines = [];
  lines.push("# Fase 1 — evidência de aceitação com `aimforge-arena.exe`");
  lines.push("");
  lines.push(`- Executado em: ${report.startedAt}`);
  lines.push(`- Binários: \`${path.relative(root, arenaSource)}\`, \`${path.relative(root, coreSource)}\` (copiados para \`%TEMP%\` antes de rodar)`);
  lines.push(`- Resultado: **${report.ok ? "PASSOU" : "FALHOU"}**`);
  if (report.error) lines.push(`- Erro: ${report.error}`);
  lines.push("");
  if (report.steps.attach) {
    lines.push("## Anexo e verificação");
    lines.push("");
    lines.push(`- attach ok: ${report.steps.attach.ok} · verify ok: ${report.steps.attach.verifyOk} · fault: ${report.steps.attach.firstFault ?? "—"}`);
    for (const s of report.steps.attach.signatures) lines.push(`  - \`${s.id}\`: ${s.ok ? "ok" : "FALHOU"} @ ${s.address ?? "—"}`);
    lines.push("");
  }
  if (report.metrics) {
    lines.push("## Métricas do loop fechado (SendInput real → câmera do arena → leitura)");
    lines.push("");
    lines.push("| métrica | valor |");
    lines.push("|---|---|");
    for (const [key, value] of Object.entries(report.metrics)) lines.push(`| ${key} | ${value} |`);
    lines.push("");
    lines.push("Primeiras/últimas amostras do alvo travado:");
    lines.push("");
    lines.push("| t (ms) | tick | alvo | x | y | dist | caixa | dx | dy | sent |");
    lines.push("|---|---|---|---|---|---|---|---|---|---|");
    const sampleRows = [...report.samples.slice(0, 6), ...report.samples.slice(-6)];
    for (const s of sampleRows) {
      lines.push(`| ${s.at} | ${s.tick} | ${s.locked ?? "—"} | ${s.lockedX ?? "—"} | ${s.lockedY ?? "—"} | ${s.lockedDist ?? "—"} | ${s.lockedBox ? "sim" : "não"} | ${s.moveDx} | ${s.moveDy} | ${s.sentPackets} |`);
    }
    lines.push("");
  }
  if (report.checks) {
    lines.push("## Checagens");
    lines.push("");
    for (const [key, value] of Object.entries(report.checks)) lines.push(`- ${value ? "PASSOU" : "FALHOU"} — \`${key}\``);
    lines.push("");
  }
  lines.push(`Relatório completo: [fase1-arena.json](<${path.relative(root, jsonPath).replace(/\\/g, "/")}>)`);
  writeFileSync(path.join(outDir, "fase1-arena.md"), lines.join("\n") + "\n", "utf8");
  console.log(JSON.stringify({ ok: report.ok, error: report.error ?? null, checks: report.checks, metrics: report.metrics }, null, 2));
  if (!report.ok) console.error("report:", jsonPath);
  process.exit(report.ok ? 0 : 1);
}
