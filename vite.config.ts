/// <reference types="vitest/config" />
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

export default defineConfig({
  root: ".",
  plugins: [react()],
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  build: { outDir: "dist" },
  test: {
    environment: "jsdom",
    setupFiles: ["ui/test/setup.ts"],
    include: ["ui/**/*.test.{ts,tsx}"],
  },
});
