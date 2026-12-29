#!/usr/bin/env node
/**
 * Dependency-free Chrome DevTools Protocol helper for the AIMFORGE web preview.
 *
 * Usage:
 *   node tools/preview-shot.mjs --url "http://127.0.0.1:1420/?fresh=1" --out tmp/shot.png \
 *        [--size 1440x900] [--wait 1400] [--eval "js"] [--eval "js"] ... \
 *        [--png-each tmp/step] [--keep]
 *
 * Every --eval is a JS expression evaluated in the page (await allowed). After each
 * --eval a PNG is written to `<png-each>-<n>.png` when --png-each is given.
 * The final state is always written to --out. Console errors and uncaught exceptions
 * are printed to stdout as `[console:<type>] ...` / `[exception] ...` lines.
 */
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";

const args = process.argv.slice(2);
function flag(name, fallback = null) {
  const i = args.indexOf(`--${name}`);
  return i >= 0 ? args[i + 1] : fallback;
}
function flags(name) {
  const out = [];
  args.forEach((a, i) => {
    if (a === `--${name}`) out.push(args[i + 1]);
  });
  return out;
}

const url = flag("url", "http://127.0.0.1:1420/?fresh=1");
const out = flag("out", "tmp/shot.png");
const size = flag("size", "1440x900");
const wait = Number(flag("wait", "1400"));
const evals = flags("eval");
const pngEach = flag("png-each", null);
const port = Number(flag("port", "9333"));
const [width, height] = size.split("x").map(Number);

function findChrome() {
  const candidates = [
    process.env.CHROME_PATH,
    "C:/Program Files/Google/Chrome/Application/chrome.exe",
    "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
    "C:/Users/Administrator/AppData/Local/ms-playwright/chromium-1117/chrome-win/chrome.exe",
  ].filter(Boolean);
  for (const c of candidates) if (existsSync(c)) return c;
  throw new Error("No Chromium/Chrome/Edge executable found. Set CHROME_PATH.");
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function main() {
  const chrome = findChrome();
  const profile = mkdtempSync(path.join(tmpdir(), "aimforge-cdp-"));
  const proc = spawn(
    chrome,
    [
      "--headless=new",
      "--disable-gpu",
      "--hide-scrollbars",
      "--no-first-run",
      "--no-default-browser-check",
      `--remote-debugging-port=${port}`,
      `--user-data-dir=${profile}`,
      `--window-size=${width},${height}`,
      "about:blank",
    ],
    { stdio: "ignore" },
  );

  let wsUrl = null;
  for (let i = 0; i < 80 && !wsUrl; i += 1) {
    await sleep(150);
    try {
      const list = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
      const page = list.find((t) => t.type === "page");
      if (page) wsUrl = page.webSocketDebuggerUrl;
    } catch {
      /* not up yet */
    }
  }
  if (!wsUrl) throw new Error("Chromium did not expose a page target in time");

  const ws = new WebSocket(wsUrl);
  await new Promise((resolve, reject) => {
    ws.addEventListener("open", resolve, { once: true });
    ws.addEventListener("error", reject, { once: true });
  });

  let nextId = 1;
  const pending = new Map();
  const logs = [];
  ws.addEventListener("message", (event) => {
    const msg = JSON.parse(event.data);
    if (msg.id && pending.has(msg.id)) {
      const { resolve, reject } = pending.get(msg.id);
      pending.delete(msg.id);
      if (msg.error) reject(new Error(`${msg.error.message} (${msg.error.code})`));
      else resolve(msg.result);
      return;
    }
    if (msg.method === "Runtime.consoleAPICalled") {
      const text = msg.params.args.map((a) => a.value ?? a.description ?? a.type).join(" ");
      if (msg.params.type === "error" || msg.params.type === "warning") logs.push(`[console:${msg.params.type}] ${text}`);
    }
    if (msg.method === "Runtime.exceptionThrown") {
      const d = msg.params.exceptionDetails;
      logs.push(`[exception] ${d.exception?.description ?? d.text}`);
    }
    if (msg.method === "Log.entryAdded" && (msg.params.entry.level === "error" || msg.params.entry.level === "warning")) {
      logs.push(`[log:${msg.params.entry.level}] ${msg.params.entry.text} ${msg.params.entry.url ?? ""}`);
    }
  });

  const send = (method, params = {}) =>
    new Promise((resolve, reject) => {
      const id = nextId++;
      pending.set(id, { resolve, reject });
      ws.send(JSON.stringify({ id, method, params }));
    });

  await send("Page.enable");
  await send("Runtime.enable");
  await send("Log.enable");
  await send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false });
  await send("Page.navigate", { url: url.startsWith("http") ? url : `file://${path.resolve(url)}` });
  await sleep(wait);

  async function evaluate(expression) {
    const res = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true, userGesture: true });
    if (res.exceptionDetails) {
      const text = res.exceptionDetails.exception?.description ?? res.exceptionDetails.text;
      logs.push(`[eval-error] ${text}`);
      return undefined;
    }
    return res.result?.value;
  }

  async function shot(file) {
    const res = await send("Page.captureScreenshot", { format: "png", captureBeyondViewport: false });
    mkdirSync(path.dirname(path.resolve(file)), { recursive: true });
    writeFileSync(file, Buffer.from(res.data, "base64"));
    return file;
  }

  for (let i = 0; i < evals.length; i += 1) {
    const value = await evaluate(evals[i]);
    if (value !== undefined) console.log(`[eval ${i + 1}] ${typeof value === "string" ? value : JSON.stringify(value)}`);
    await sleep(420);
    if (pngEach) {
      const file = `${pngEach}-${i + 1}.png`;
      await shot(file);
      console.log(`[png] ${file}`);
    }
  }

  await shot(out);
  console.log(`[png] ${out}`);
  for (const line of logs) console.log(line);

  ws.close();
  if (args.includes("--keep")) {
    console.log(`[chrome] kept alive on port ${port} (profile ${profile})`);
  } else {
    proc.kill();
  }
}

main().catch((err) => {
  console.error(`preview-shot failed: ${err.message}`);
  process.exit(1);
});
