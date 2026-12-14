/// <reference types="vitest/config" />
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// Конфигурация Vite для оболочки Tauri 2 (ТЗ 4.2). Порт фиксирован: его ждёт `devUrl`
// в src-tauri/tauri.conf.json.
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: "127.0.0.1",
    // Поставляемые шрифты лежат вне ui/ (assets/fonts — единый источник, ADR-0002):
    // dev-серверу разрешено отдавать только этот каталог сверх проекта.
    fs: {
      // Пути — относительно корня проекта Vite (ui/).
      allow: [".", "../assets/fonts"],
    },
  },
  envPrefix: ["VITE_", "TAURI_ENV_"],
  build: {
    target: "es2022",
    sourcemap: false,
    outDir: "dist",
    emptyOutDir: true,
  },
  test: {
    environment: "jsdom",
    globals: true,
    setupFiles: ["./src/test/setup.ts"],
    include: ["src/**/*.test.{ts,tsx}"],
  },
});
