import path from "node:path";
import process from "node:process";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

const host = process.env.TAURI_DEV_HOST;

// `vite build --mode demo`: the web demo, with Tauri swapped for canned answers (src/demo).
const stubs = path.resolve(__dirname, "./src/demo/tauri-stubs.ts");
const demoAliases = {
  "@tauri-apps/api/core": path.resolve(__dirname, "./src/demo/core.ts"),
  "@tauri-apps/api/event": stubs,
  "@tauri-apps/api/app": stubs,
  "@tauri-apps/plugin-opener": stubs,
  "@tauri-apps/plugin-process": stubs,
  "@tauri-apps/plugin-updater": stubs,
  "@tauri-apps/plugin-notification": stubs,
  "@tauri-apps/plugin-barcode-scanner": stubs,
};

export default defineConfig(({ mode }) => ({
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: { ...(mode === "demo" ? demoAliases : {}), "@": path.resolve(__dirname, "./src") },
  },
  // Tauri needs: Rust errors visible, a fixed port, and src-tauri out of the watcher.
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: { ignored: ["**/src-tauri/**"] },
  },
}));
