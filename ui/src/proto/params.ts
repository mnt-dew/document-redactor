// Параметры запуска прототипов из адреса страницы (S0-22, S0-23), например `?proto=edit` или
// `?proto=layout&doc=contract100&zoom=150&selfcheck=all`. Нужны, чтобы самопроверку можно
// было запустить без щелчков (на Linux в S0-25 — так же).
import type { ProtoDocument } from "../core/types";
import { clampZoom } from "./selfCheck";

export type SelfCheckMode = "none" | "current" | "all";

/** Какой прототип открыть: просмотр с самопроверкой (S0-22) или редактор (S0-23). */
export type ProtoMode = "layout" | "edit";

export interface ProtoParams {
  /** Открыть прототип сразу (`proto=layout` или `proto=edit`). */
  open: boolean;
  mode: ProtoMode;
  document: ProtoDocument;
  /** Масштаб, доля (1 = 100 %). */
  zoom: number;
  selfCheck: SelfCheckMode;
}

export const DEFAULT_PARAMS: ProtoParams = {
  open: false,
  mode: "layout",
  document: "contract100",
  zoom: 1,
  selfCheck: "none",
};

/** Разбирает строку запроса; неизвестные значения заменяются значениями по умолчанию. */
export function parseProtoParams(search: string): ProtoParams {
  const q = new URLSearchParams(search);
  const doc = q.get("doc");
  const zoomPercent = Number(q.get("zoom") ?? "100");
  const check = q.get("selfcheck");
  return {
    open: q.get("proto") === "layout" || q.get("proto") === "edit",
    mode: q.get("proto") === "edit" ? "edit" : "layout",
    document: doc === "contractShort" ? "contractShort" : "contract100",
    zoom: Number.isFinite(zoomPercent) ? clampZoom(zoomPercent / 100) : 1,
    selfCheck: check === "all" ? "all" : check === "1" || check === "current" ? "current" : "none",
  };
}
