import path from "node:path";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { rendererChunk } from "./scripts/renderer-chunks";

export default defineConfig(() => {
  const plugins = [react()];
  return {
    root: "src",
    plugins,
    base: "./",
    build: {
      outDir: "../dist",
      emptyOutDir: true,
      rollupOptions: {
        input: {
          app: path.resolve(__dirname, "src/index.html"),
          analytics: path.resolve(__dirname, "src/analytics.html"),
        },
        output: {
          manualChunks: rendererChunk,
        },
      },
    },
    server: {
      port: 3001,
      strictPort: true,
      warmup: {
        clientFiles: [
          "./main.tsx",
          "./App.tsx",
          "./components/agents/AgentConnectionsPage.tsx",
        ],
      },
    },
    resolve: {
      alias: {
        "@": path.resolve(__dirname, "./src"),
      },
    },
    clearScreen: false,
    envPrefix: ["VITE_", "TAURI_"],
  };
});
