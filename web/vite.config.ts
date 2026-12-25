import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

/**
 * `vite build` writes `dist/`, which `zettel-server` embeds with rust-embed when
 * built with `--features embed-ui`. `base: "/"` keeps deep links working on a
 * hard refresh behind the server's SPA fallback.
 *
 * In dev, `/api` is proxied to the Rust server (`mise run dev:server`).
 */
const apiTarget = process.env.ZETTEL_API_URL ?? "http://127.0.0.1:8080";

export default defineConfig({
  base: "/",
  plugins: [react(), tailwindcss()],
  server: {
    proxy: {
      "/api": { target: apiTarget, changeOrigin: true },
    },
  },
  build: {
    outDir: "dist",
    emptyOutDir: true,
    sourcemap: false,
  },
  test: {
    environment: "jsdom",
    setupFiles: ["./src/test/setup.ts"],
    include: ["src/**/*.{test,spec}.{ts,tsx}"],
    css: false,
  },
});
