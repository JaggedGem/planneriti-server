import { defineConfig, devices } from "@playwright/test";

const origin = "http://localhost:4174";

export default defineConfig({
  testDir: "tests",
  tsconfig: "./tsconfig.app.json",
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  reporter: "list",
  use: {
    ...devices["Desktop Chrome"],
    baseURL: origin,
    trace: "retain-on-failure",
    launchOptions: { executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE },
  },
  webServer: {
    command: "pnpm preview --host localhost --port 4174",
    url: origin,
    timeout: 30_000,
  },
});
