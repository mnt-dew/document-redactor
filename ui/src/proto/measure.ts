// Измерение строк постраничного вида на экране (S0-22): getClientRects() текста каждой
// строки и положение маркера базовой линии. Сравнение — в selfCheck.ts (чистая функция).
import type { FontStatus, MeasuredLine } from "./selfCheck";

/** Атрибуты разметки, которые ставит ProtoPages. */
export const LINE_SELECTOR = "[data-line-key]";
export const TEXT_SELECTOR = "[data-line-text]";
export const BASELINE_SELECTOR = "[data-line-baseline]";
export const PAGE_SELECTOR = "[data-page-index]";

/** Начертания поставляемых шрифтов (src/styles/fonts.css), проверяемые перед замером. */
export const FONT_FACES: readonly string[] = [
  "PT Astra Serif",
  "Liberation Sans",
  "Liberation Mono",
].flatMap((family) => [
  `normal 400 16px "RDK ${family}"`,
  `normal 700 16px "RDK ${family}"`,
  `italic 400 16px "RDK ${family}"`,
  `italic 700 16px "RDK ${family}"`,
]);

/** Загружает все начертания и сообщает, какие доступны. */
export async function loadFonts(): Promise<FontStatus[]> {
  const fonts = document.fonts;
  await Promise.all(FONT_FACES.map((f) => fonts.load(f).catch(() => [])));
  await fonts.ready;
  return FONT_FACES.map((font) => ({ font, loaded: fonts.check(font) }));
}

/**
 * Число визуальных строк по прямоугольникам фрагментов текста. Фрагменты одной строки
 * перекрываются по вертикали (даже при разном кегле); новая строка — фрагмент, который
 * начинается не выше низа текущей.
 */
export function countRows(rects: readonly { top: number; bottom: number }[]): number {
  const sorted = [...rects].sort((x, y) => x.top - y.top);
  let rows = 0;
  let rowBottom = Number.NEGATIVE_INFINITY;
  for (const r of sorted) {
    if (r.top >= rowBottom - 0.5) {
      rows++;
      rowBottom = r.bottom;
    } else {
      rowBottom = Math.max(rowBottom, r.bottom);
    }
  }
  return rows;
}

function textRects(container: Element): DOMRect[] {
  const rects: DOMRect[] = [];
  const walker = document.createTreeWalker(container, NodeFilter.SHOW_TEXT);
  const range = document.createRange();
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    if (!node.nodeValue) continue;
    range.selectNodeContents(node);
    for (const r of Array.from(range.getClientRects())) {
      if (r.width > 0 || r.height > 0) rects.push(r);
    }
  }
  return rects;
}

/**
 * Измеряет все строки внутри `root`. Координаты переводятся в CSS px страницы: экранный
 * прямоугольник минус левый верхний угол страницы, делённый на масштаб.
 */
export function measureLines(root: HTMLElement, zoom: number): MeasuredLine[] {
  const out: MeasuredLine[] = [];
  for (const page of Array.from(root.querySelectorAll(PAGE_SELECTOR))) {
    const origin = page.getBoundingClientRect();
    const toX = (x: number) => (x - origin.left) / zoom;
    const toY = (y: number) => (y - origin.top) / zoom;
    for (const line of Array.from(page.querySelectorAll(LINE_SELECTOR))) {
      const key = line.getAttribute("data-line-key") ?? "";
      const text = line.querySelector(TEXT_SELECTOR);
      const marker = line.querySelector(BASELINE_SELECTOR);
      const rects = text ? textRects(text) : [];
      const left = rects.length > 0 ? Math.min(...rects.map((r) => r.left)) : null;
      const right = rects.length > 0 ? Math.max(...rects.map((r) => r.right)) : null;
      out.push({
        key,
        text: text?.textContent ?? "",
        leftPx: left === null ? null : toX(left),
        rightPx: right === null ? null : toX(right),
        baselinePx: marker ? toY(marker.getBoundingClientRect().bottom) : null,
        rows: countRows(rects),
      });
    }
  }
  return out;
}

/** Ждёт, пока браузер применит изменения разметки (два кадра). */
export function nextFrames(): Promise<void> {
  return new Promise((resolve) => {
    requestAnimationFrame(() => {
      requestAnimationFrame(() => {
        resolve();
      });
    });
  });
}
