import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vitest/config";

const backend = process.env.TOKENVEIL_BACKEND ?? "http://127.0.0.1:8500";

export default defineConfig({
  plugins: [svelte()],
  // A constant, so that the demonstration is not even built for a normal image.
  define: { __DEMO__: JSON.stringify(process.env.VITE_DEMO === "1") },
  build: {
    target: ["chrome111", "safari16.4", "firefox115"],
    // Data URIs would need a wider Content-Security-Policy.
    assetsInlineLimit: 0,
    modulePreload: { polyfill: false },
  },
  server: { proxy: { "/api": backend, "/connect": backend, "/disconnect": backend } },
  test: { environment: "jsdom", include: ["tests/**/*.test.ts"] },
  resolve: process.env.VITEST ? { conditions: ["browser"] } : {},
});
