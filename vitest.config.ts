import os from "node:os";
import path from "node:path";
import { defineConfig } from "vitest/config";

const cpuCount = os.availableParallelism?.() ?? os.cpus().length;
const maxWorkers = process.env.CI
  ? Math.max(2, Math.min(cpuCount, 4))
  : Math.max(2, Math.min(cpuCount - 2, 8));

const nodeOnlyTests = [
  "tests/utils/**/*.test.{ts,js}",
  "tests/lib/**/*.test.{ts,js}",
  "tests/types/**/*.test.{ts,js}",
  "tests/scripts/**/*.test.{ts,js}",
  "tests/config/**/*.test.{ts,js}",
  "src/lib/**/*.test.ts",
  "src/utils/**/*.test.ts",
  "src/config/**/*.test.ts",
];

const jsdomRequiredInNodeDirs = [
  "tests/lib/analytics.test.ts",
  "tests/lib/clipboard.test.ts",
  "tests/lib/diagnosticsApi.test.ts",
  "tests/lib/frontendLogger.test.ts",
  "tests/lib/modelsDevAutoSync.test.ts",
];

export default defineConfig({
  // Tests need JSX conversion, not the production plugin's Fast Refresh hooks.
  // Keep the browser application and Node test environment explicit.
  esbuild: { jsx: "automatic" },
  resolve: {
    alias: {
      "@": path.resolve(__dirname, "./src"),
    },
  },
  test: {
    maxWorkers,
    globals: true,
    coverage: {
      reporter: ["text", "lcov"],
    },
    projects: [
      {
        extends: true,
        test: {
          name: "node",
          environment: "node",
          include: nodeOnlyTests,
          exclude: jsdomRequiredInNodeDirs,
        },
      },
      {
        extends: true,
        test: {
          name: "jsdom",
          environment: "jsdom",
          include: [
            "src/**/*.{test,spec}.{ts,tsx,js,jsx}",
            "tests/**/*.{test,spec}.{ts,tsx,js,jsx}",
          ],
          exclude: [
            ...nodeOnlyTests.filter(
              (pattern) => pattern !== "tests/lib/**/*.test.{ts,js}",
            ),
            "tests/lib/!(analytics|clipboard|diagnosticsApi|frontendLogger|modelsDevAutoSync).test.{ts,js}",
          ],
          setupFiles: ["./tests/setupGlobals.ts", "./tests/setupTests.ts"],
        },
      },
    ],
  },
});
