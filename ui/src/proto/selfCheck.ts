// Геометрическая самопроверка постраничного вида (прототип P-1, S0-22; ADR-0001, K1 и K6).
// Чистые функции: сравнение измеренных на экране строк (getClientRects) с LayoutResult
// и сборка отчёта в JSON. Измерение DOM — в measure.ts.
//
// В отчёт не попадает текст документа (NFR-5): только номера страниц и строк,
// идентификатор абзаца и смещения.
import type { LineBox, ProtoLayoutDocument } from "../core/types";
import type { RenderLine } from "./layoutModel";

/** K1 (ADR-0001): правый край строки по ширине ±1 CSS px при масштабе 100 %. */
export const K1_TOLERANCE_PX = 1;

/** Масштабы прототипа (K6: 50–200 %). */
export const ZOOM_LEVELS = [0.5, 0.75, 1, 1.25, 1.5, 2] as const;
export const MIN_ZOOM = 0.5;
export const MAX_ZOOM = 2;

/** Не больше стольких расхождений в отчёте на один прогон (остальные только считаются). */
export const MAX_REPORTED_MISMATCHES = 200;

export function clampZoom(zoom: number): number {
  if (!Number.isFinite(zoom)) return 1;
  return Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, zoom));
}

/**
 * Допуск в CSS px страницы при масштабе `zoom`. При 100 % и крупнее — K1 (1 px). При
 * уменьшении один экранный пиксель покрывает 1/zoom px страницы, поэтому допуск растёт
 * так же (при 50 % — 2 px страницы = 1 px экрана).
 */
export function toleranceForZoom(zoom: number): number {
  return K1_TOLERANCE_PX / Math.min(1, clampZoom(zoom));
}

/**
 * Строка, измеренная на экране. Координаты — CSS px страницы (без масштаба: экранные
 * координаты относительно страницы, делённые на масштаб).
 */
export interface MeasuredLine {
  key: string;
  /** Текст, который отрисован в строке (textContent). */
  text: string;
  /** Левый край первого и правый край последнего фрагмента текста; null — текста нет. */
  leftPx: number | null;
  rightPx: number | null;
  /** Положение базовой линии (низ нулевого маркера с vertical-align: baseline). */
  baselinePx: number | null;
  /** Сколько визуальных строк заняла строка (больше 1 — браузер перенёс текст). */
  rows: number;
}

export type MismatchKind = "coverage" | "missing" | "text" | "wrap" | "left" | "right" | "baseline";

/** Виды расхождений, которые входят в критерий K1. */
export const K1_KINDS: readonly MismatchKind[] = [
  "coverage",
  "missing",
  "text",
  "wrap",
  "left",
  "right",
];

export interface Mismatch {
  kind: MismatchKind;
  page: number;
  line: number;
  paragraphId: string;
  start: number;
  end: number;
  expectedPx?: number;
  actualPx?: number;
  deltaPx?: number;
}

export interface MaxDeltas {
  leftPx: number;
  rightPx: number;
  baselinePx: number;
}

export interface CompareResult {
  zoom: number;
  tolerancePx: number;
  lines: number;
  /** Строки с текстом, у которых сверялись левый и правый края. */
  linesWithText: number;
  mismatchCount: number;
  countsByKind: Record<MismatchKind, number>;
  maxAbsDelta: MaxDeltas;
  mismatches: Mismatch[];
  truncated: boolean;
}

function round(v: number): number {
  return Math.round(v * 1000) / 1000;
}

/**
 * Сравнивает строки на экране с раскладкой ядра.
 *
 * Проверки для каждой строки LayoutResult:
 * - `missing` — строка не найдена на экране;
 * - `text` — отрисован не тот текст (K1: «100 % строк по составу символов»);
 * - `wrap` — браузер разбил строку на несколько визуальных (переносы должны быть только
 *   ядра; K1, K6);
 * - `left`, `right` — левый и правый края текста, допуск `tolerancePx` (K1);
 * - `baseline` — базовая линия, тот же допуск (дополнительная проверка для K5).
 */
export function compareLines(
  expected: readonly RenderLine[],
  measured: readonly MeasuredLine[],
  zoom: number,
  tolerancePx: number = toleranceForZoom(zoom),
): CompareResult {
  const byKey = new Map<string, MeasuredLine>();
  for (const m of measured) byKey.set(m.key, m);

  const countsByKind: Record<MismatchKind, number> = {
    coverage: 0,
    missing: 0,
    text: 0,
    wrap: 0,
    left: 0,
    right: 0,
    baseline: 0,
  };
  const maxAbsDelta: MaxDeltas = { leftPx: 0, rightPx: 0, baselinePx: 0 };
  const mismatches: Mismatch[] = [];
  let mismatchCount = 0;
  let linesWithText = 0;

  for (const e of expected) {
    const base = {
      page: e.page,
      line: e.line,
      paragraphId: e.paragraphId,
      start: e.start,
      end: e.end,
    };
    const push = (m: Mismatch) => {
      mismatchCount++;
      countsByKind[m.kind]++;
      if (mismatches.length < MAX_REPORTED_MISMATCHES) mismatches.push(m);
    };
    const geometry = (
      kind: "left" | "right" | "baseline",
      expectedPx: number,
      actualPx: number | null,
    ) => {
      if (actualPx === null) {
        push({ kind, ...base, expectedPx: round(expectedPx) });
        return;
      }
      const delta = actualPx - expectedPx;
      const field = `${kind}Px` as const;
      maxAbsDelta[field] = Math.max(maxAbsDelta[field], Math.abs(delta));
      if (Math.abs(delta) > tolerancePx) {
        push({
          kind,
          ...base,
          expectedPx: round(expectedPx),
          actualPx: round(actualPx),
          deltaPx: round(delta),
        });
      }
    };

    const m = byKey.get(e.key);
    if (!m) {
      push({ kind: "missing", ...base });
      continue;
    }
    if (m.text !== e.text) push({ kind: "text", ...base });
    if (m.rows > 1) push({ kind: "wrap", ...base });
    if (e.text.length > 0) {
      linesWithText++;
      geometry("left", e.leftPx, m.leftPx);
      geometry("right", e.rightPx, m.rightPx);
    }
    geometry("baseline", e.baselinePx, m.baselinePx);
  }

  return {
    zoom,
    tolerancePx,
    lines: expected.length,
    linesWithText,
    mismatchCount,
    countsByKind,
    maxAbsDelta: {
      leftPx: round(maxAbsDelta.leftPx),
      rightPx: round(maxAbsDelta.rightPx),
      baselinePx: round(maxAbsDelta.baselinePx),
    },
    mismatches,
    truncated: mismatchCount > mismatches.length,
  };
}

/**
 * Покрытие текста строками (K1, «100 % строк по составу символов»), по LayoutResult и
 * тексту абзацев, без отрисовки. Для каждого абзаца, в порядке строк на страницах:
 * - у абзаца есть хотя бы одна строка (у пустого — пустая);
 * - первая строка начинается с 0, каждая следующая — там, где кончилась предыдущая;
 * - последняя кончается на длине текста абзаца в UTF-16;
 * - `start <= bodyEnd <= end`;
 * - строка ссылается на существующий абзац.
 * Позиция расхождения «страница -1, строка -1» — у абзаца нет строк.
 */
export function checkCoverage(doc: ProtoLayoutDocument): Mismatch[] {
  const out: Mismatch[] = [];
  const lengths = new Map<string, number>();
  for (const p of doc.paragraphs) {
    lengths.set(
      p.id,
      p.runs.reduce((n, r) => n + r.text.length, 0),
    );
  }
  interface Placed {
    page: number;
    line: number;
    box: LineBox;
  }
  const byParagraph = new Map<string, Placed[]>();
  const bad = (at: Placed) => {
    out.push({
      kind: "coverage",
      page: at.page,
      line: at.line,
      paragraphId: at.box.paragraphId,
      start: at.box.start,
      end: at.box.end,
    });
  };
  for (const page of doc.layout.pages) {
    page.lines.forEach((box, line) => {
      const at = { page: page.index, line, box };
      if (!lengths.has(box.paragraphId)) {
        bad(at);
        return;
      }
      const list = byParagraph.get(box.paragraphId) ?? [];
      list.push(at);
      byParagraph.set(box.paragraphId, list);
    });
  }
  for (const [id, len] of lengths) {
    const lines = byParagraph.get(id) ?? [];
    if (lines.length === 0) {
      out.push({ kind: "coverage", page: -1, line: -1, paragraphId: id, start: 0, end: len });
      continue;
    }
    let expectedStart = 0;
    lines.forEach((at, i) => {
      const { start, end, bodyEnd } = at.box;
      const isLast = i === lines.length - 1;
      if (
        start !== expectedStart ||
        !(start <= bodyEnd && bodyEnd <= end) ||
        (isLast && end !== len)
      ) {
        bad(at);
      }
      expectedStart = end;
    });
  }
  return out;
}

/** Состояние шрифта на момент проверки. */
export interface FontStatus {
  font: string;
  loaded: boolean;
}

export interface SelfCheckEnvironment {
  userAgent: string;
  devicePixelRatio: number;
  createdAt: string;
  fonts: FontStatus[];
}

export interface SelfCheckReport {
  kind: "rdk-layout-selfcheck";
  version: 1;
  task: "S0-22";
  criteria: string;
  document: string;
  engineVersion: string;
  fontSetHash: string;
  pages: number;
  environment: SelfCheckEnvironment;
  /**
   * K1 пройден во всех прогонах: все шрифты загружены, нет расхождений видов
   * missing/text/wrap/left/right сверх допуска.
   */
  passed: boolean;
  /** Базовая линия всех строк в пределах допуска (дополнительная проверка, в K1 не входит). */
  baselineWithinTolerance: boolean;
  /** Покрытие текста строками (checkCoverage), не зависит от масштаба. */
  coverage: { mismatchCount: number; mismatches: Mismatch[]; truncated: boolean };
  /** K6: при всех масштабах строки те же и не переносятся браузером. */
  zoomInvariant: boolean;
  runs: CompareResult[];
}

export interface ReportInput {
  document: string;
  engineVersion: string;
  fontSetHash: string;
  pages: number;
  environment: SelfCheckEnvironment;
  coverage: readonly Mismatch[];
  runs: CompareResult[];
}

export function buildReport(input: ReportInput): SelfCheckReport {
  const fontsOk = input.environment.fonts.every((f) => f.loaded);
  const coverageOk = input.coverage.length === 0;
  const runsOk =
    coverageOk &&
    input.runs.length > 0 &&
    input.runs.every((r) => K1_KINDS.every((kind) => r.countsByKind[kind] === 0));
  const baselineOk = input.runs.every((r) => r.countsByKind.baseline === 0);
  const zoomInvariant =
    input.runs.length > 0 &&
    input.runs.every(
      (r) => r.countsByKind.missing === 0 && r.countsByKind.text === 0 && r.countsByKind.wrap === 0,
    );
  return {
    kind: "rdk-layout-selfcheck",
    version: 1,
    task: "S0-22",
    criteria:
      "K1: состав символов строк 100 %, правый край ±1 CSS px при 100 % " +
      "(при масштабе < 100 % допуск 1 экранный px = 1/масштаб px страницы); " +
      "K6: при 50–200 % строки не переносятся заново",
    document: input.document,
    engineVersion: input.engineVersion,
    fontSetHash: input.fontSetHash,
    pages: input.pages,
    environment: input.environment,
    passed: fontsOk && runsOk,
    baselineWithinTolerance: baselineOk,
    coverage: {
      mismatchCount: input.coverage.length,
      mismatches: input.coverage.slice(0, MAX_REPORTED_MISMATCHES),
      truncated: input.coverage.length > MAX_REPORTED_MISMATCHES,
    },
    zoomInvariant,
    runs: input.runs,
  };
}
