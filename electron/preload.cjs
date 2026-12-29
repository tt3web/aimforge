// Preload: the only renderer <-> main door. Runs sandboxed with contextIsolation.
const { contextBridge, ipcRenderer } = require("electron");

const bridge = {
  /** Invoke a core method over JSON-RPC; rejects with the core error string. */
  invoke: (method, params) => ipcRenderer.invoke("aimforge:invoke", method, params ?? {}),
  /** Subscribe to core push events ({ name, payload }). Returns an unsubscribe fn. */
  onEvent: (handler) => {
    const listener = (_event, payload) => {
      try {
        handler(payload);
      } catch (error) {
        console.error("aimforge event handler failed", error);
      }
    };
    ipcRenderer.on("aimforge:event", listener);
    return () => ipcRenderer.removeListener("aimforge:event", listener);
  },
  /** Frameless window controls. */
  window: {
    minimize: () => ipcRenderer.send("aimforge:window", "minimize"),
    toggleMaximize: () => ipcRenderer.send("aimforge:window", "toggleMaximize"),
    close: () => ipcRenderer.send("aimforge:window", "close"),
    /** True when the main window is shown (false while hidden in the tray). */
    visible: () => ipcRenderer.invoke("aimforge:window-visible"),
  },
  /** Transparent click-through overlay window; all calls resolve to visibility. */
  overlay: {
    toggle: () => ipcRenderer.invoke("aimforge:overlay", "toggle"),
    show: () => ipcRenderer.invoke("aimforge:overlay", "show"),
    hide: () => ipcRenderer.invoke("aimforge:overlay", "hide"),
    state: () => ipcRenderer.invoke("aimforge:overlay", "state"),
  },
};

contextBridge.exposeInMainWorld("aimforge", bridge);
