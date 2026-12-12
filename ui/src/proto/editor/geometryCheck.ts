// Проверка геометрии редактируемого вида (S0-23): совпадают ли строки на экране с раскладкой
// ядра. Для каждой строки — экранные прямоугольники первого и последнего видимого символа
// (EditorView.coordsAtPos) против LineBox: левый и правый край ±1 px (как K1), оба символа в
// пределах строки по вертикали.
import type { PlacedLine } from "./layoutStore";

export const TOLERANCE_PX = 1;

export interface CharBox {
  left: number;
  right: number;
  top: number;
  bottom: number;
}

export interface LineSample {
  paragraphId: string;
  start: number;
  /** Ожидаемые координаты (CSS px ленты страниц). */
  expectedLeft: number;
  expectedRight: number;
  expectedTop: number;
  expectedBottom: number;
  /** Первый и последний видимый символ (null — пустая строка). */
  first: CharBox | null;
  last: CharBox | null;
  /** Проверять правый край (нет дефиса-виджета и висячих символов внутри body). */
  checkRight: boolean;
}

export interface GeometryMismatch {
  paragraphId: string;
  start: number;
  kind: "left" | "right" | "vertical";
  deltaPx: number;
}

export interface GeometryResult {
  lines: number;
  mismatches: GeometryMismatch[];
}

export function compareGeometry(samples: readonly LineSample[]): GeometryResult {
  const mismatches: GeometryMismatch[] = [];
  for (const s of samples) {
    if (!s.first || !s.last) continue;
    const dl = s.first.left - s.expectedLeft;
    if (Math.abs(dl) > TOLERANCE_PX) {
      mismatches.push({ paragraphId: s.paragraphId, start: s.start, kind: "left", deltaPx: dl });
    }
    if (s.checkRight) {
      const dr = s.last.right - s.expectedRight;
      if (Math.abs(dr) > TOLERANCE_PX) {
        mismatches.push({ paragraphId: s.paragraphId, start: s.start, kind: "right", deltaPx: dr });
      }
    }
    for (const c of [s.first, s.last]) {
      const mid = (c.top + c.bottom) / 2;
      if (mid < s.expectedTop - TOLERANCE_PX || mid > s.expectedBottom + TOLERANCE_PX) {
        const d = mid < s.expectedTop ? mid - s.expectedTop : mid - s.expectedBottom;
        mismatches.push({
          paragraphId: s.paragraphId,
          start: s.start,
          kind: "vertical",
          deltaPx: d,
        });
        break;
      }
    }
  }
  return { lines: samples.length, mismatches };
}

/** Ожидаемые координаты строки на ленте (без экранных замеров). */
export function expectedOf(line: PlacedLine, marginLeftPx: number) {
  const left = marginLeftPx + line.offsetPx;
  return {
    expectedLeft: left,
    expectedRight: left + line.box.widthEmu / 9525,
    expectedTop: line.topPx,
    expectedBottom: line.bottomPx,
  };
}
