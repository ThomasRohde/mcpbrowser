import { defineConfig } from "@playwright/test";

const baseURL = "http://127.0.0.1:4189/canvas/";
export default defineConfig({
  testMatch: "*.spec.mjs",
  outputDir: "output/results",
  workers: 2,
  use: {
    baseURL,
    channel: process.env.CHANNEL || (process.platform === "win32" ? "chrome" : undefined),
    viewport: { width: 1440, height: 900 },
    trace: "retain-on-failure",
  },
  webServer: { command: "node server.mjs", env: { PORT: "4189" }, url: baseURL, reuseExistingServer: !process.env.CI },
});
