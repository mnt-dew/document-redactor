// Типы контракта «ядро ↔ интерфейс» (ADR-0003). Сами типы генерируются из Rust (ts-rs)
// в src/core/generated/. Каталог generated/ целиком генерируемый: вручную не правим и
// своих файлов туда не кладём (перегенерация удаляет лишние, а проверка на них падает).
// Перегенерация из корня репозитория:
//   RDK_UPDATE_BINDINGS=1 cargo test -p redakcia-app export_bindings
// PowerShell:
//   $env:RDK_UPDATE_BINDINGS=1; cargo test -p redakcia-app export_bindings; Remove-Item Env:RDK_UPDATE_BINDINGS

import type { CoreError } from "./generated/CoreError";

export type { Align } from "./generated/Align";
export type { AppInfo } from "./generated/AppInfo";
export type { CoreError } from "./generated/CoreError";
export type { ErrorCode } from "./generated/ErrorCode";
export type { FontLicense } from "./generated/FontLicense";
export type { LayoutDelta } from "./generated/LayoutDelta";
export type { LayoutPatch } from "./generated/LayoutPatch";
export type { LayoutResult } from "./generated/LayoutResult";
export type { LineBox } from "./generated/LineBox";
export type { LineFont } from "./generated/LineFont";
export type { OsKind } from "./generated/OsKind";
export type { PageGeometry } from "./generated/PageGeometry";
export type { PageLayout } from "./generated/PageLayout";
export type { ParagraphInput } from "./generated/ParagraphInput";
export type { ProtoDocument } from "./generated/ProtoDocument";
export type { ProtoFont } from "./generated/ProtoFont";
export type { ProtoLayoutDocument } from "./generated/ProtoLayoutDocument";
export type { ProtoParagraph } from "./generated/ProtoParagraph";
export type { ProtoPdfExport } from "./generated/ProtoPdfExport";
export type { ProtoRun } from "./generated/ProtoRun";
export type { RunInput } from "./generated/RunInput";
export type { Timings } from "./generated/Timings";
export type { WebviewEngine } from "./generated/WebviewEngine";
export type { WebviewInfo } from "./generated/WebviewInfo";

export function isCoreError(value: unknown): value is CoreError {
  if (typeof value !== "object" || value === null) return false;
  const v = value as Record<string, unknown>;
  return typeof v["code"] === "string" && typeof v["message"] === "string";
}
