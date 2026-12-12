// Страницы раскладки ядра в интерфейсе редактора (S0-23; ADR-0001, вариант C1): применение
// LayoutDelta и строки по абзацам в координатах сплошной ленты страниц. Чистые функции.
import type { LayoutDelta, LineBox, PageGeometry, PageLayout } from "../../core/types";
import { emuToPx } from "../layoutModel";

/** Промежуток между страницами на экране, CSS px. */
export const PAGE_GAP_PX = 16;

/** Строка в координатах ленты страниц (CSS px от верха первой страницы). */
export interface PlacedLine {
  page: number;
  box: LineBox;
  topPx: number;
  baselinePx: number;
  bottomPx: number;
  heightPx: number;
  /** Отступ левого края строки от левого поля страницы. */
  offsetPx: number;
  wordSpacingPx: number;
}

/**
 * Применяет дельту: изменённые страницы заменяются по индексу, лишние удаляются. Возвращает
 * новый массив (старый не меняется). Ошибка — если в дельте разрыв в нумерации страниц: это
 * значит, что состояние интерфейса и ядра разошлось.
 */
export function applyDelta(pages: readonly PageLayout[], delta: LayoutDelta): PageLayout[] {
  const next = pages.slice(0, Math.max(pages.length, delta.pageCount));
  for (const page of delta.changedPages) {
    if (page.index > next.length) {
      throw new Error("раскладка: страницы дельты идут не подряд");
    }
    next[page.index] = page;
  }
  next.length = delta.pageCount;
  // Array.from: «дыры» массива превращаются в undefined и ловятся проверкой.
  const dense: (PageLayout | undefined)[] = Array.from(next);
  for (const page of dense) {
    if (page === undefined) throw new Error("раскладка: нет страницы после дельты");
  }
  return next;
}

/** Высота страницы с промежутком (шаг ленты), CSS px. */
export function pageStridePx(geometry: PageGeometry): number {
  return emuToPx(geometry.heightEmu) + PAGE_GAP_PX;
}

/** Строки по абзацам (в порядке на страницах) в координатах ленты. */
export function linesByParagraph(
  pages: readonly PageLayout[],
  geometry: PageGeometry,
): Map<string, PlacedLine[]> {
  const stride = pageStridePx(geometry);
  const out = new Map<string, PlacedLine[]>();
  for (const page of pages) {
    const pageTop = page.index * stride;
    for (const box of page.lines) {
      const topPx = pageTop + emuToPx(box.topEmu);
      const heightPx = emuToPx(box.heightEmu);
      const placed: PlacedLine = {
        page: page.index,
        box,
        topPx,
        baselinePx: pageTop + emuToPx(box.baselineEmu),
        bottomPx: topPx + heightPx,
        heightPx,
        offsetPx: emuToPx(box.xEmu - geometry.marginLeftEmu),
        wordSpacingPx: emuToPx(box.extraWordSpacingEmu),
      };
      const list = out.get(box.paragraphId);
      if (list) list.push(placed);
      else out.set(box.paragraphId, [placed]);
    }
  }
  return out;
}
