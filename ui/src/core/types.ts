// Типы контракта «ядро ↔ интерфейс» (план этапа 0, раздел 3; ADR-0003).
// Временная ручная копия: в задаче S0-05 заменяется типами, сгенерированными ts-rs
// в src/core/generated/.

export type ErrorCode = "invalid_argument" | "not_found" | "io" | "font" | "layout" | "internal";

export interface CoreError {
  code: ErrorCode;
  /** По-русски, без текста документа и персональных данных (NFR-5). */
  message: string;
}

export interface WebviewInfo {
  engine: "webview2" | "webkitgtk";
  version: string;
}

export interface AppInfo {
  appVersion: string;
  coreVersion: string;
  os: "windows" | "linux";
  osRelease: string;
  webview: WebviewInfo;
  fontSetHash: string;
}

export function isCoreError(value: unknown): value is CoreError {
  if (typeof value !== "object" || value === null) return false;
  const v = value as Record<string, unknown>;
  return typeof v["code"] === "string" && typeof v["message"] === "string";
}
