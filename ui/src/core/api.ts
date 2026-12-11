// Единственная точка вызова команд ядра (ADR-0003 п. 4, SHELL-1).
// Только этот файл может импортировать @tauri-apps/* — проверяется ESLint.
import { invoke } from "@tauri-apps/api/core";
import type { AppInfo } from "./types";

/** Версии приложения и ядра, ОС и WebView (команда `app_info`). */
export function appInfo(): Promise<AppInfo> {
  return invoke<AppInfo>("app_info");
}
