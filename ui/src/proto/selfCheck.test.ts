import { describe, expect, it } from "vitest";
import { buildPages, type RenderLine } from "./layoutModel";
import { countRows } from "./measure";
import {
  buildReport,
  checkCoverage,
  clampZoom,
  compareLines,
  K1_TOLERANCE_PX,
  MAX_REPORTED_MISMATCHES,
  type CompareResult,
  type MeasuredLine,
  toleranceForZoom,
} from "./selfCheck";
import { fixtureDocument, PARA_1, PARA_2 } from "./test/fixture";

const expected: RenderLine[] = buildPages(fixtureDocument()).flatMap((p) => p.lines);

/** Идеальный замер: всё ровно как в раскладке. */
function perfect(): MeasuredLine[] {
  return expected.map((e) => ({
    key: e.key,
    text: e.text,
    leftPx: e.text ? e.leftPx : null,
    rightPx: e.text ? e.rightPx : null,
    baselinePx: e.baselinePx,
    rows: e.text ? 1 : 0,
  }));
}

function withLine(index: number, patch: Partial<MeasuredLine>): MeasuredLine[] {
  return perfect().map((m, i) => (i === index ? { ...m, ...patch } : m));
}

describe("допуск и масштаб", () => {
  it("K1: ±1 CSS px при 100 % и крупнее", () => {
    expect(K1_TOLERANCE_PX).toBe(1);
    expect(toleranceForZoom(1)).toBe(1);
    expect(toleranceForZoom(2)).toBe(1);
  });

  it("при уменьшении допуск — один экранный пиксель", () => {
    expect(toleranceForZoom(0.5)).toBe(2);
    expect(toleranceForZoom(0.75)).toBeCloseTo(1.333, 3);
  });

  it("масштаб ограничен 50–200 % (K6)", () => {
    expect(clampZoom(0.1)).toBe(0.5);
    expect(clampZoom(5)).toBe(2);
    expect(clampZoom(Number.NaN)).toBe(1);
  });
});

describe("compareLines", () => {
  it("идеальный замер — 0 расхождений", () => {
    const r = compareLines(expected, perfect(), 1);
    expect(r.mismatchCount).toBe(0);
    expect(r.lines).toBe(3);
    expect(r.linesWithText).toBe(2);
    expect(r.maxAbsDelta).toEqual({ leftPx: 0, rightPx: 0, baselinePx: 0 });
  });

  it("правый край в пределах ±1 px — не расхождение", () => {
    const right = (expected[0]?.rightPx ?? 0) + 0.99;
    const r = compareLines(expected, withLine(0, { rightPx: right }), 1);
    expect(r.mismatchCount).toBe(0);
    expect(r.maxAbsDelta.rightPx).toBeCloseTo(0.99, 3);
  });

  it("правый край дальше допуска — расхождение с величиной", () => {
    const right = (expected[0]?.rightPx ?? 0) - 1.5;
    const r = compareLines(expected, withLine(0, { rightPx: right }), 1);
    expect(r.mismatchCount).toBe(1);
    expect(r.countsByKind.right).toBe(1);
    expect(r.mismatches[0]).toMatchObject({
      kind: "right",
      page: 0,
      line: 0,
      start: 0,
      end: 25,
      deltaPx: -1.5,
    });
  });

  it("при 50 % тот же сдвиг 1,5 px в допуске (2 px страницы)", () => {
    const right = (expected[0]?.rightPx ?? 0) - 1.5;
    expect(compareLines(expected, withLine(0, { rightPx: right }), 0.5).mismatchCount).toBe(0);
  });

  it("другой текст, перенос браузером и пропавшая строка", () => {
    const measured = perfect();
    measured[0] = { ...measured[0], text: "другое" } as MeasuredLine;
    measured[1] = { ...measured[1], rows: 2 } as MeasuredLine;
    measured.pop();
    const r = compareLines(expected, measured, 1);
    expect(r.countsByKind).toMatchObject({ text: 1, wrap: 1, missing: 1 });
  });

  it("нет прямоугольников текста у непустой строки — расхождение left/right", () => {
    const r = compareLines(expected, withLine(1, { leftPx: null, rightPx: null }), 1);
    expect(r.countsByKind).toMatchObject({ left: 1, right: 1 });
  });

  it("у пустой строки края не сверяются, базовая линия — да", () => {
    const base = (expected[2]?.baselinePx ?? 0) + 3;
    const r = compareLines(expected, withLine(2, { baselinePx: base }), 1);
    expect(r.countsByKind).toMatchObject({ left: 0, right: 0, baseline: 1 });
  });

  it("отчёт не содержит текста строк (NFR-5)", () => {
    const measured = perfect().map((m) => ({ ...m, text: "x", rightPx: 0 }));
    const json = JSON.stringify(compareLines(expected, measured, 1));
    expect(json).not.toContain("Цена");
    expect(json).not.toContain("усмотрено");
  });

  it("список расхождений ограничен, счётчик — полный", () => {
    const first = expected[0];
    if (!first) throw new Error("нет строки");
    const many: RenderLine[] = Array.from({ length: MAX_REPORTED_MISMATCHES + 50 }, (_, i) => ({
      ...first,
      key: `0:${String(i)}`,
      line: i,
    }));
    const r = compareLines(many, [], 1);
    expect(r.mismatchCount).toBe(MAX_REPORTED_MISMATCHES + 50);
    expect(r.mismatches).toHaveLength(MAX_REPORTED_MISMATCHES);
    expect(r.truncated).toBe(true);
  });
});

describe("buildReport", () => {
  const env = {
    userAgent: "test",
    devicePixelRatio: 1,
    createdAt: "2026-12-12T00:00:00.000Z",
    fonts: [{ font: 'normal 400 16px "RDK PT Astra Serif"', loaded: true }],
  };
  const input = (runs: CompareResult[], fontsLoaded = true) => ({
    document: "contractShort",
    engineVersion: "0.1.0",
    fontSetHash: "ab",
    pages: 2,
    environment: { ...env, fonts: env.fonts.map((f) => ({ ...f, loaded: fontsLoaded })) },
    coverage: [],
    runs,
  });

  it("всё совпало при всех масштабах — K1 и K6 пройдены", () => {
    const runs = [0.5, 1, 2].map((z) => compareLines(expected, perfect(), z));
    const report = buildReport(input(runs));
    expect(report).toMatchObject({
      kind: "rdk-layout-selfcheck",
      task: "S0-22",
      passed: true,
      zoomInvariant: true,
      baselineWithinTolerance: true,
    });
    expect(JSON.parse(JSON.stringify(report))).toEqual(report);
  });

  it("расхождение по базовой линии не валит K1, но отмечается", () => {
    const base = (expected[0]?.baselinePx ?? 0) + 2;
    const report = buildReport(
      input([compareLines(expected, withLine(0, { baselinePx: base }), 1)]),
    );
    expect(report.passed).toBe(true);
    expect(report.baselineWithinTolerance).toBe(false);
  });

  it("перенос браузером валит K1 и K6", () => {
    const report = buildReport(input([compareLines(expected, withLine(0, { rows: 2 }), 1.5)]));
    expect(report.passed).toBe(false);
    expect(report.zoomInvariant).toBe(false);
  });

  it("незагруженный шрифт — K1 не пройден", () => {
    const report = buildReport(input([compareLines(expected, perfect(), 1)], false));
    expect(report.passed).toBe(false);
  });

  it("нарушение покрытия текста — K1 не пройден", () => {
    const mismatch = {
      kind: "coverage" as const,
      page: 0,
      line: 1,
      paragraphId: "p",
      start: 3,
      end: 5,
    };
    const report = buildReport({
      ...input([compareLines(expected, perfect(), 1)]),
      coverage: [mismatch],
    });
    expect(report.passed).toBe(false);
    expect(report.coverage.mismatchCount).toBe(1);
  });

  it("без прогонов — не пройдено", () => {
    expect(buildReport(input([])).passed).toBe(false);
  });
});

describe("countRows", () => {
  it("фрагменты разного кегля на одной строке — одна строка", () => {
    expect(
      countRows([
        { top: 10, bottom: 31 },
        { top: 14, bottom: 30 },
      ]),
    ).toBe(1);
  });

  it("фрагмент ниже — вторая строка", () => {
    expect(
      countRows([
        { top: 10, bottom: 31 },
        { top: 31.5, bottom: 52 },
      ]),
    ).toBe(2);
  });

  it("нет фрагментов — 0", () => {
    expect(countRows([])).toBe(0);
  });
});

describe("checkCoverage", () => {
  it("строки покрывают текст абзацев подряд и полностью", () => {
    expect(checkCoverage(fixtureDocument())).toEqual([]);
  });

  it("дыра между строками", () => {
    const doc = fixtureDocument();
    const second = doc.layout.pages[0]?.lines[1];
    if (!second) throw new Error("нет строки");
    second.start = 26;
    expect(checkCoverage(doc)).toEqual([
      { kind: "coverage", page: 0, line: 1, paragraphId: PARA_1, start: 26, end: 41 },
    ]);
  });

  it("последняя строка не доходит до конца абзаца", () => {
    const doc = fixtureDocument();
    const second = doc.layout.pages[0]?.lines[1];
    if (!second) throw new Error("нет строки");
    second.end = 40;
    second.bodyEnd = 40;
    expect(checkCoverage(doc).map((m) => [m.page, m.line])).toEqual([[0, 1]]);
  });

  it("bodyEnd вне [start, end]", () => {
    const doc = fixtureDocument();
    const first = doc.layout.pages[0]?.lines[0];
    if (!first) throw new Error("нет строки");
    first.bodyEnd = 30;
    expect(checkCoverage(doc).map((m) => [m.page, m.line])).toEqual([[0, 0]]);
  });

  it("абзац без строк и строка чужого абзаца", () => {
    const doc = fixtureDocument();
    const page1 = doc.layout.pages[1];
    const empty = page1?.lines[0];
    if (!page1 || !empty) throw new Error("нет строки");
    page1.lines = [{ ...empty, paragraphId: "нет-такого" }];
    expect(checkCoverage(doc).map((m) => [m.paragraphId, m.page, m.line])).toEqual([
      ["нет-такого", 1, 0],
      [PARA_2, -1, -1],
    ]);
  });
});

describe("текст строки — независимо от отрисовки", () => {
  it("ожидаемый текст = текст абзаца [start, bodyEnd) + «-», а не склейка отрезков", () => {
    const doc = fixtureDocument();
    const [line] = buildPages(doc).flatMap((p) => p.lines);
    expect(line?.text).toBe("Цена 3\u00A0500\u00A0000 руб. пред\u00AD-");
    // Отрисовано без дефиса — расхождение text.
    const measured = perfect().map((m, i) =>
      i === 0 ? { ...m, text: "Цена 3\u00A0500\u00A0000 руб. пред\u00AD" } : m,
    );
    expect(compareLines(expected, measured, 1).countsByKind.text).toBe(1);
  });
});
