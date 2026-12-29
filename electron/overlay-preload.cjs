// Overlay preload: read-only telemetry feed from the main process. No IPC
// invoke, no Node access in the page.
const { contextBridge, ipcRenderer } = require("electron");

contextBridge.exposeInMainWorld("aimforgeOverlay", {
  /** Subscribe to `engine://telemetry` payloads forwarded by main.cjs. */
  onTelemetry(handler) {
    if (typeof handler !== "function") return () => {};
    const listener = (_event, payload) => handler(payload);
    ipcRenderer.on("overlay:telemetry", listener);
    return () => ipcRenderer.removeListener("overlay:telemetry", listener);
  },
});
