// AIMFORGE Electron shell: owns the window and one aimforge-core child process.
// The renderer talks to the core through `window.aimforge` (preload.cjs):
//   window.aimforge.invoke(method, params)  -> ipcMain "aimforge:invoke" -> JSON-RPC line
//   window.aimforge.onEvent(handler)        <- "aimforge:event" { name, payload }
//   window.aimforge.window.{minimize,toggleMaximize,close}
const { app, BrowserWindow, ipcMain, Menu, shell, screen, Tray, nativeImage } = require("electron");
const { spawn } = require("node:child_process");
const { existsSync, readFileSync, writeFileSync } = require("node:fs");
const path = require("node:path");
const readline = require("node:readline");
const root = path.resolve(__dirname, "..");
const APP_ID = "com.aimforge.desktop";
const devUrl = process.env.AIMFORGE_DEV_URL || "";

app.setAppUserModelId(APP_ID);
// Chromium profile lives next to the database, same folder Tauri used.
// AIMFORGE_DATA_DIR overrides it for portable runs, tests and locked-down hosts.
const dataDir = process.env.AIMFORGE_DATA_DIR || path.join(app.getPath("appData"), APP_ID);
app.setPath("userData", dataDir);

function resolveCorePath() {
  if (process.env.AIMFORGE_CORE) return process.env.AIMFORGE_CORE;
  if (app.isPackaged) return path.join(process.resourcesPath, "core", "aimforge-core.exe");
  const debug = path.join(root, "crates", "aimforge-core", "target", "debug", "aimforge-core.exe");
  const release = path.join(root, "crates", "aimforge-core", "target", "release", "aimforge-core.exe");
  if (existsSync(debug)) return debug;
  return release;
}

/* ------------------------------------------------------------------ */
/*  Core process + JSON-RPC client                                     */
/* ------------------------------------------------------------------ */

class CoreClient {
  constructor() {
    this.child = null;
    this.nextId = 1;
    this.pending = new Map();
    this.exited = true;
    this.exitInfo = null;
  }

  broadcast(channel, payload) {
    for (const win of BrowserWindow.getAllWindows()) {
      if (!win.isDestroyed()) win.webContents.send(channel, payload);
    }
  }

  start() {
    const exe = resolveCorePath();
    if (!existsSync(exe)) {
      throw new Error(`aimforge-core not found at ${exe} â€” run "npm run core:build" first`);
    }
    const child = spawn(exe, ["--data-dir", dataDir], {
      stdio: ["pipe", "pipe", "pipe"],
      windowsHide: true,
      env: { ...process.env, AIMFORGE_RUNTIME_VERSION: process.versions.electron ?? "electron" },
    });
    this.child = child;
    this.exited = false;
    child.stderr.setEncoding("utf8");
    child.stderr.on("data", (text) => process.stderr.write(`[core] ${text}`));
    const lines = readline.createInterface({ input: child.stdout });
    lines.on("line", (line) => this.handleLine(line));
    child.on("error", (error) => this.handleExit(-1, String(error)));
    child.on("exit", (code, signal) => this.handleExit(code, signal));
  }

  handleLine(line) {
    let message;
    try {
      message = JSON.parse(line);
    } catch {
      process.stderr.write(`[core] unparseable stdout line: ${line.slice(0, 200)}\n`);
      return;
    }
    if (message.method === "event" && message.params) {
      const { name, payload } = message.params;
      if (name === "engine://telemetry") lastTelemetry = payload;
      if (name === "engine://telemetry" && overlayVisible) sendOverlayTelemetry(payload);
      if (name === "hotkey://action" && payload && payload.action === "overlay_toggle") {
        setOverlayVisible(!overlayVisible);
      }
      this.broadcast("aimforge:event", message.params);
      return;
    }
    const pending = this.pending.get(message.id);
    if (!pending) {
      process.stderr.write(`[core] response without pending request: ${line.slice(0, 200)}\n`);
      return;
    }
    this.pending.delete(message.id);
    if (message.error !== undefined) pending.reject(new Error(String(message.error)));
    else pending.resolve(message.result);
  }

  handleExit(code, signal) {
    if (this.exited && this.exitInfo) return;
    this.exited = true;
    this.exitInfo = { code, signal };
    for (const pending of this.pending.values()) {
      pending.reject(new Error(`aimforge-core exited (code ${code}${signal ? `, ${signal}` : ""})`));
    }
    this.pending.clear();
    if (!app.isQuitting) {
      process.stderr.write(`[core] exited unexpectedly: code=${code} signal=${signal}\n`);
      this.broadcast("aimforge:event", { name: "core://exit", payload: { code, signal } });
    }
  }

  call(method, params) {
    if (!this.child || this.exited) {
      return Promise.reject(new Error("aimforge-core is not running"));
    }
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(new Error(`core request '${method}' timed out after 120 s`));
      }, 120_000);
      this.pending.set(id, {
        resolve: (value) => {
          clearTimeout(timer);
          resolve(value);
        },
        reject: (error) => {
          clearTimeout(timer);
          reject(error);
        },
      });
      this.child.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", id, method, params: params ?? {} })}\n`);
    });
  }

  /** Closes stdin (core flushes the active session) and waits, then kills. */
  stop() {
    const child = this.child;
    if (!child || this.exited) return Promise.resolve();
    this.exitInfo = { code: 0, signal: null };
    return new Promise((resolve) => {
      let settled = false;
      const done = () => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        resolve();
      };
      const timer = setTimeout(() => {
        if (!this.exited) child.kill();
        done();
      }, 2500);
      child.once("exit", done);
      child.stdin.end();
    });
  }
}

const core = new CoreClient();
app.isQuitting = false;

/* ------------------------------------------------------------------ */
/*  Overlay (transparent, click-through, always on top)                */
/* ------------------------------------------------------------------ */

let mainWin = null;
let overlayWin = null;
let overlayVisible = false;
let lastTelemetry = null;

function createOverlay() {
  if (overlayWin && !overlayWin.isDestroyed()) return overlayWin;
  const bounds = screen.getPrimaryDisplay().bounds;
  overlayWin = new BrowserWindow({
    x: bounds.x,
    y: bounds.y,
    width: bounds.width,
    height: bounds.height,
    transparent: true,
    frame: false,
    resizable: false,
    movable: false,
    minimizable: false,
    maximizable: false,
    focusable: false,
    skipTaskbar: true,
    show: false,
    hasShadow: false,
    alwaysOnTop: true,
    fullscreenable: false,
    backgroundColor: "#00000000",
    webPreferences: {
      preload: path.join(__dirname, "overlay-preload.cjs"),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
      spellcheck: false,
    },
  });
  overlayWin.setIgnoreMouseEvents(true);
  overlayWin.setAlwaysOnTop(true, "screen-saver");
  overlayWin.setVisibleOnAllWorkspaces(true, { visibleOnFullScreen: true });
  overlayWin.on("closed", () => {
    overlayWin = null;
    overlayVisible = false;
  });
  overlayWin.webContents.once("did-finish-load", () => {
    if (overlayVisible && lastTelemetry) sendOverlayTelemetry(lastTelemetry);
  });
  void overlayWin.loadFile(path.join(__dirname, "overlay.html"));
  return overlayWin;
}

function sendOverlayTelemetry(payload) {
  if (!overlayWin || overlayWin.isDestroyed() || !overlayVisible) return;
  if (overlayWin.webContents.isLoading()) return;
  overlayWin.webContents.send("overlay:telemetry", payload);
}

function setOverlayVisible(visible) {
  const win = createOverlay();
  overlayVisible = Boolean(visible);
  if (overlayVisible) {
    const bounds = screen.getPrimaryDisplay().bounds;
    win.setBounds(bounds);
    win.showInactive();
    win.setAlwaysOnTop(true, "screen-saver");
    if (lastTelemetry) sendOverlayTelemetry(lastTelemetry);
  } else if (win && !win.isDestroyed()) {
    win.hide();
  }
  for (const other of BrowserWindow.getAllWindows()) {
    if (other !== overlayWin && !other.isDestroyed()) {
      other.webContents.send("aimforge:event", {
        name: "overlay://state",
        payload: { visible: overlayVisible },
      });
    }
  }
  return overlayVisible;
}

/** Tells the core whether the AIMFORGE window owns the focus (hotkey gate). */
function reportFocus(focused) {
  if (!core.child || core.exited) return;
  core.call("app_focus", { focused: Boolean(focused) }).catch(() => {});
}

/* ------------------------------------------------------------------ */
/*  Window, tray and persisted window state                            */
/* ------------------------------------------------------------------ */

let tray = null;
let stateTimer = null;
const windowStateFile = path.join(dataDir, "window-state.json");

/** Loads the last window geometry, ignoring files that land off-screen. */
function loadWindowState() {
  try {
    const raw = JSON.parse(readFileSync(windowStateFile, "utf8"));
    if (!raw || !Number.isFinite(raw.width) || !Number.isFinite(raw.height)) return null;
    if (raw.width < 800 || raw.height < 500) return null;
    const onScreen = screen.getAllDisplays().some((display) => {
      const area = display.workArea;
      const overlapX = Math.min(raw.x + raw.width, area.x + area.width) - Math.max(raw.x, area.x);
      const overlapY = Math.min(raw.y + raw.height, area.y + area.height) - Math.max(raw.y, area.y);
      return overlapX >= 120 && overlapY >= 80;
    });
    return onScreen ? raw : null;
  } catch {
    return null;
  }
}

function persistWindowState(win) {
  if (!win || win.isDestroyed()) return;
  try {
    const bounds = typeof win.getNormalBounds === "function" ? win.getNormalBounds() : win.getBounds();
    writeFileSync(windowStateFile, JSON.stringify({ x: bounds.x, y: bounds.y, width: bounds.width, height: bounds.height, maximized: win.isMaximized() }), "utf8");
  } catch {
    // Persisting geometry is best-effort; never block closing the window.
  }
}

function scheduleStateSave(win) {
  if (stateTimer) clearTimeout(stateTimer);
  stateTimer = setTimeout(() => {
    stateTimer = null;
    persistWindowState(win);
  }, 400);
}

function trayIconPath() {
  const packaged = process.resourcesPath ? path.join(process.resourcesPath, "icon.ico") : "";
  const dev = path.join(root, "build", "icon.ico");
  if (app.isPackaged && packaged && existsSync(packaged)) return packaged;
  if (existsSync(dev)) return dev;
  return packaged;
}

function showMainWindow() {
  if (!mainWin || mainWin.isDestroyed()) {
    createWindow(false);
    return;
  }
  if (mainWin.isMinimized()) mainWin.restore();
  mainWin.show();
  mainWin.focus();
}

function createTray() {
  if (tray) return tray;
  const iconPath = trayIconPath();
  const image = iconPath && existsSync(iconPath) ? nativeImage.createFromPath(iconPath) : nativeImage.createEmpty();
  try {
    tray = new Tray(image);
  } catch (error) {
    process.stderr.write(`[aimforge] tray unavailable: ${error instanceof Error ? error.message : String(error)}\n`);
    tray = null;
    return null;
  }
  tray.setToolTip("AIMFORGE");
  tray.setContextMenu(
    Menu.buildFromTemplate([
      { label: "Abrir AIMFORGE", click: () => showMainWindow() },
      { type: "separator" },
      { label: "Sair", click: () => app.quit() },
    ]),
  );
  tray.on("click", () => showMainWindow());
  tray.on("double-click", () => showMainWindow());
  return tray;
}

function createWindow(startMinimized = false) {
  const saved = loadWindowState();
  const win = new BrowserWindow({
    title: "AIMFORGE",
    width: saved?.width ?? 1440,
    height: saved?.height ?? 900,
    x: saved?.x,
    y: saved?.y,
    minWidth: 1080,
    minHeight: 700,
    center: !saved,
    frame: false,
    resizable: true,
    show: false,
    backgroundColor: "#0B0B0F",
    webPreferences: {
      preload: path.join(__dirname, "preload.cjs"),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
      spellcheck: false,
    },
  });
  mainWin = win;
  if (saved?.maximized) win.maximize();
  win.once("ready-to-show", () => {
    if (startMinimized) return; // hidden in the tray until the icon is clicked
    win.show();
    win.focus();
  });
  // Focus gate: while AIMFORGE owns the focus the core must not fire global
  // hotkeys (and must release a held aim key).
  win.on("focus", () => reportFocus(true));
  win.on("blur", () => reportFocus(false));
  win.on("minimize", () => reportFocus(false));
  win.on("hide", () => reportFocus(false));
  win.on("resize", () => scheduleStateSave(win));
  win.on("move", () => scheduleStateSave(win));
  win.on("maximize", () => scheduleStateSave(win));
  win.on("unmaximize", () => scheduleStateSave(win));
  win.on("close", (event) => {
    persistWindowState(win);
    if (app.isQuitting) return;
    // Closing hides to the tray: the core keeps running and recording, and the
    // tray icon (or a second launch) brings the window back. "Sair" quits.
    event.preventDefault();
    win.hide();
  });
  win.on("closed", () => {
    if (mainWin === win) mainWin = null;
    reportFocus(false);
  });
  win.webContents.setWindowOpenHandler(({ url }) => {
    if (/^https?:\/\//i.test(url)) void shell.openExternal(url);
    return { action: "deny" };
  });
  if (devUrl) {
    void win.loadURL(devUrl);
  } else {
    void win.loadFile(path.join(root, "dist", "index.html"));
  }
  return win;
}

/* ------------------------------------------------------------------ */
/*  IPC bridge                                                         */
/* ------------------------------------------------------------------ */

ipcMain.handle("aimforge:invoke", (_event, method, params) => {
  if (typeof method !== "string" || method.length === 0) {
    return Promise.reject(new Error("invoke: method must be a non-empty string"));
  }
  return core.call(method, params);
});

ipcMain.handle("aimforge:overlay", (_event, action) => {
  if (action === "toggle") return setOverlayVisible(!overlayVisible);
  if (action === "show") return setOverlayVisible(true);
  if (action === "hide") return setOverlayVisible(false);
  return overlayVisible;
});

ipcMain.handle("aimforge:window-visible", () => Boolean(mainWin && !mainWin.isDestroyed() && mainWin.isVisible()));

ipcMain.on("aimforge:window", (event, action) => {
  const win = BrowserWindow.fromWebContents(event.sender);
  if (!win) return;
  if (action === "minimize") win.minimize();
  else if (action === "toggleMaximize") {
    if (win.isMaximized()) win.unmaximize();
    else win.maximize();
  } else if (action === "close") win.close();
});

/* ------------------------------------------------------------------ */
/*  Lifecycle                                                          */
/* ------------------------------------------------------------------ */

const gotLock = app.requestSingleInstanceLock();
if (!gotLock) {
  app.quit();
} else {
  app.on("second-instance", () => {
    showMainWindow();
  });

  app.whenReady().then(async () => {
    Menu.setApplicationMenu(null);
    try {
      core.start();
    } catch (error) {
      process.stderr.write(`[aimforge] ${error instanceof Error ? error.message : String(error)}\n`);
      app.exit(1);
      return;
    }
    // Start in the tray when Settings says so; fall back to a visible window
    // if the settings read fails for any reason.
    let startMinimized = false;
    try {
      const settings = await core.call("settings_get");
      startMinimized = Boolean(settings && settings.startMinimized === true);
    } catch {
      startMinimized = false;
    }
    createWindow(startMinimized);
    createTray();
    app.on("activate", () => {
      showMainWindow();
    });
  });

  app.on("window-all-closed", () => app.quit());

  app.on("before-quit", (event) => {
    if (app.isQuitting) return;
    event.preventDefault();
    app.isQuitting = true;
    if (mainWin && !mainWin.isDestroyed()) persistWindowState(mainWin);
    if (tray) {
      tray.destroy();
      tray = null;
    }
    void core.stop().finally(() => app.quit());
  });
}
