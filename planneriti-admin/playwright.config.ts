import { existsSync } from "node:fs";

import { chromium, defineConfig, devices } from "@playwright/test";
import { process } from "zod/v4/core";

const origin = "http://localhost:4174";
const outputDir = "node_modules/.tmp/playwright-dist";
const executablePath = process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE;
const hasBundledChromium = existsSync(chromium.executablePath());

export default defineConfig({
  testDir: "tests",
  tsconfig: "./tsconfig.app.json",
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  reporter: "list",
  use: {
    ...devices["Desktop Chrome"],
    ...(executablePath ?
      { launchOptions: { executablePath } }
    : {
        channel: hasBundledChromium || process.env.CI ? "chromium" : "chrome",
      }),
    baseURL: origin,
    trace: "retain-on-failure",
  },
  webServer: {
    command: `pnpm build --outDir ${outputDir} && pnpm preview --outDir ${outputDir} --host localhost --port 4174`,
    env: { VITE_API_BASE_URL: "/api/admin" },
    url: origin,
    timeout: 30_000,
  },
});
