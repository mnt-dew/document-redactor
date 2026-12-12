// Типы контракта «ядро ↔ интерфейс» (ADR-0003). Сами типы генерируются из Rust (ts-rs)
// в src/core/generated/. Каталог generated/ целиком генерируемый: вручную не правим и
// своих файлов туда не кладём (перегенерация удаляет лишние, а проверка на них падает).
// Перегенерация из корня репозитория:
//   RDK_UPDATE_BINDINGS=1 cargo test -p redakcia-app export_bindings
// PowerShell:
//   $env:RDK_UPDATE_BINDINGS=1; cargo test -p redakcia-app export_bindings; Remove-Item Env:RDK_UPDATE_BINDINGS

import type { CoreError } from "./generated/CoreError";

export type { AppInfo } from "./generated/AppInfo";
export type { CoreError } from "./generated/CoreError";
export type { ErrorCode } from "./generated/ErrorCode";
export type { OsKind } from "./generated/OsKind";
export type { WebviewEngine } from "./generated/WebviewEngine";
export type { WebviewInfo } from "./generated/WebviewInfo";

export function isCoreError(value: unknown): value is CoreError {
  if (typeof value !== "object" || value === null) return false;
  const v = value as Record<string, unknown>;
  return typeof v["code"] === "string" && typeof v["message"] === "string";
}
