import { defineConfig } from "vite";
import { fileURLToPath } from "node:url";
import react from "@vitejs/plugin-react";

// Set by the Tauri CLI. macOS builds must run in the WebKit of macOS 10.13.
const mac = (process.env.TAURI_ENV_PLATFORM ?? process.platform) === "darwin";

export default defineConfig({
  resolve: { alias: { "#legacy": fileURLToPath(new URL(mac ? "src/mac/legacy.ts" : "src/mac/modern.ts", import.meta.url)) } },
  plugins: [react()],
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  build: { target: mac ? "safari11" : "es2022", chunkSizeWarningLimit: 2000 },
});
