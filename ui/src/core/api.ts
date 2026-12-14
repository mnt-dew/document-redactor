// Единственная точка вызова команд ядра (ADR-0003 п. 4, SHELL-1).
// Только этот файл может импортировать @tauri-apps/* — проверяется ESLint.
// Каждая экспортируемая функция — обёртка ровно одной команды из
// generated/commands.json; соответствие проверяет api.test.ts.
import { invoke } from "@tauri-apps/api/core";
import type {
  AppInfo,
  FontLicense,
  LayoutDelta,
  LayoutPatch,
  ProtoDocument,
  ProtoLayoutDocument,
  ProtoPdfExport,
} from "./types";

/** Версии приложения и ядра, ОС и WebView (команда `app_info`). */
export function appInfo(): Promise<AppInfo> {
  return invoke<AppInfo>("app_info");
}

/**
 * Поставляемые шрифты и тексты их лицензий из ресурсов пакета (команда `font_licenses`,
 * окно «О программе»; OFL 1.1 требует показывать уведомление о правах и текст лицензии).
 */
export function fontLicenses(): Promise<FontLicense[]> {
  return invoke<FontLicense[]>("font_licenses");
}

/**
 * Прототип P-1 (S0-22): раскладка синтетического документа ядром (команда
 * `proto_layout_open`). Документ выбирается из фиксированного списка, путей нет (SHELL-1).
 */
export function protoLayoutOpen(document: ProtoDocument): Promise<ProtoLayoutDocument> {
  return invoke<ProtoLayoutDocument>("proto_layout_open", { document });
}

/**
 * Прототип P-1 (S0-23, вариант C1): пересчёт изменённых абзацев открытого сеанса
 * (команда `proto_layout_update`). Ответ — только изменившиеся страницы.
 */
export function protoLayoutUpdate(patch: LayoutPatch): Promise<LayoutDelta> {
  return invoke<LayoutDelta>("proto_layout_update", { patch });
}

/** Прототип P-1 (S0-23): закрытие сеанса раскладки (команда `proto_layout_close`). */
export function protoLayoutClose(sessionId: string): Promise<void> {
  return invoke<undefined>("proto_layout_close", { sessionId });
}

/**
 * Прототип P-1 (S0-24): экспорт открытого сеанса раскладки в PDF (команда
 * `proto_export_pdf`). Файл пишет ядро в каталог данных приложения; ответ — путь к файлу.
 */
export function protoExportPdf(sessionId: string): Promise<ProtoPdfExport> {
  return invoke<ProtoPdfExport>("proto_export_pdf", { sessionId });
}
