import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import path from "node:path";

const host = process.env.AIMFORGE_DEV_HOST;

export default defineConfig({
  // Relative asset URLs so the bundle loads from file:// inside Electron.
  base: "./",
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: {
      "@": path.resolve(__dirname, "./src"),
    },
  },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || "127.0.0.1",
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: {
      // .tmp is TEMP for esbuild/tauri/cargo on this machine, and editors/tools
      // write atomically through ".<name>.<pid>.<uuid>.tmpdir/*.tmp" folders.
      // Watching those locked temp files makes chokidar throw EBUSY and kills
      // the dev server, so they are all ignored here.
      ignored: [
        "**/src-tauri/**",
        "**/crates/**",
        "**/target/**",
        "**/.tmp/**",
        "**/tmp/**",
        "**/dist/**",
        "**/.*.tmpdir/**",
        "**/*.tmp",
      ],
    },
  },
  envPrefix: ["VITE_", "TAURI_ENV_*"],
  build: {
    target: "chrome110",
    minify: true,
    sourcemap: false,
  },
  test: {
    include: ["tests/**/*.test.ts"],
    environment: "node",
  },
});
