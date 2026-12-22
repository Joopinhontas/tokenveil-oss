import { defineConfig, devices } from "@playwright/test";

/**
 * The tests talk to the real server, seeded with demo/seed.mjs, whose AI is the
 * pretend one of demo/provider.mjs. The page is built with VITE_DEMO=1.
 * The commands are in docs/web.md.
 */
const STATE = "test-results/session.json";

export default defineConfig({
  testDir: "e2e",
  outputDir: "test-results",
  fullyParallel: true,
  workers: 3,
  // A debug server on a busy machine is slow. Waiting longer checks no less.
  timeout: 90_000,
  expect: { timeout: 15_000 },
  reporter: "list",
  use: {
    baseURL: process.env.E2E_BASE ?? "http://127.0.0.1:8500",
    locale: "fr-FR",
    trace: "retain-on-failure",
  },
  projects: [
    { name: "setup", testMatch: "session.setup.ts" },
    {
      name: "desktop",
      use: { ...devices["Desktop Chrome"], viewport: { width: 1440, height: 900 }, storageState: STATE },
      dependencies: ["setup"],
      testIgnore: "phone.spec.ts",
    },
    {
      name: "phone",
      use: { ...devices["Pixel 7"], viewport: { width: 390, height: 844 }, storageState: STATE },
      dependencies: ["setup"],
      testMatch: ["phone.spec.ts", "floating.spec.ts", "files.spec.ts", "languages.spec.ts"],
    },
    // The same journeys in the other browser of many companies. As long as all the rest, so only when asked.
    ...(process.env.E2E_FIREFOX
      ? [
          {
            name: "firefox",
            use: { ...devices["Desktop Firefox"], viewport: { width: 1440, height: 900 }, storageState: STATE },
            dependencies: ["setup"],
            testIgnore: "phone.spec.ts",
          },
        ]
      : []),
  ],
});
