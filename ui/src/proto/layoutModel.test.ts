import { describe, expect, it } from "vitest";
import type { ProtoRun } from "../core/types";
import {
  buildPages,
  cssFontFamily,
  emuToPx,
  halfPtToPx,
  indexParagraph,
  lineSegments,
} from "./layoutModel";
import { fixtureDocument, PARA_1 } from "./test/fixture";

describe("единицы", () => {
  it("EMU → CSS px при 96 dpi", () => {
    expect(emuToPx(9525)).toBe(1);
    expect(emuToPx(7_560_000)).toBeCloseTo(793.7, 1); // A4, 210 мм
  });

  it("кегль 14 пт = 18,67 px", () => {
    expect(halfPtToPx(28)).toBeCloseTo(18.6667, 4);
  });

  it("гарнитура CSS — с префиксом RDK (не системный шрифт)", () => {
    expect(cssFontFamily("PT Astra Serif")).toBe('"RDK PT Astra Serif"');
  });
});

function run(text: string, bold = false): ProtoRun {
  return {
    text,
    fontFamily: "Times New Roman",
    layoutFamily: "PT Astra Serif",
    sizeHalfPt: 28,
    bold,
    italic: false,
  };
}

describe("lineSegments", () => {
  const p = fixtureDocument().paragraphs[0];
  if (!p) throw new Error("нет абзаца");
  const index = indexParagraph(p);

  it("делит строку по фрагментам и отделяет неразрывные пробелы", () => {
    const segs = lineSegments(index, 0, 25, true);
    expect(segs.map((s) => [s.kind, s.text, s.style.bold])).toEqual([
      ["text", "Цена 3", false],
      ["nbsp", "\u00A0", false],
      ["text", "500", false],
      ["nbsp", "\u00A0", false],
      ["text", "000 руб. ", false],
      ["text", "пред\u00AD", true],
      ["hyphen", "-", true],
    ]);
  });

  it("рисует только видимую часть [start, bodyEnd): висячий пробел не рисуется", () => {
    // Строка [0, 20) с висячим пробелом в конце: ядро отдаёт bodyEnd = 19.
    const segs = lineSegments(index, 0, 19, false);
    expect(segs.map((s) => s.text).join("")).toBe("Цена 3\u00A0500\u00A0000 руб.");
  });

  it("дефис — начертанием фрагмента с мягким переносом", () => {
    const segs = lineSegments(index, 0, 25, true);
    expect(segs.at(-1)).toMatchObject({ kind: "hyphen", text: "-", style: { bold: true } });
  });

  it("мягкий перенос в конце фрагмента — дефис начертанием этого (предыдущего) фрагмента", () => {
    const idx = indexParagraph({
      id: "p",
      runs: [run("абв\u00AD"), run("где", true)],
      strut: {
        fontFamily: "Times New Roman",
        layoutFamily: "PT Astra Serif",
        sizeHalfPt: 28,
        bold: false,
        italic: false,
      },
      align: "left",
      firstLineIndentEmu: 0,
      lineSpacing240: 240,
      spaceBeforeEmu: 0,
      spaceAfterEmu: 0,
    });
    const segs = lineSegments(idx, 0, 4, true);
    expect(segs.map((s) => [s.kind, s.text, s.style.bold])).toEqual([
      ["text", "абв\u00AD", false],
      ["hyphen", "-", false],
    ]);
  });

  it("оформление фрагмента переходит в стиль отрезка", () => {
    const [seg] = lineSegments(index, 25, 41, false);
    expect(seg?.style).toEqual({
      fontFamily: '"RDK PT Astra Serif"',
      fontSizePx: halfPtToPx(28),
      bold: true,
      italic: false,
    });
  });
});

describe("buildPages", () => {
  const pages = buildPages(fixtureDocument());

  it("страницы и строки — как в LayoutResult", () => {
    expect(pages.map((p) => p.lines.length)).toEqual([2, 1]);
    expect(pages[0]?.widthPx).toBeCloseTo(793.7, 1);
    expect(pages[0]?.heightPx).toBeCloseTo(1122.5, 1);
  });

  it("координаты строки в px страницы", () => {
    const line = pages[0]?.lines[0];
    expect(line).toMatchObject({
      key: "0:0",
      page: 0,
      line: 0,
      paragraphId: PARA_1,
      start: 0,
      end: 25,
      wordSpacingPx: 2,
      text: "Цена 3\u00A0500\u00A0000 руб. пред\u00AD-",
    });
    expect(line?.leftPx).toBeCloseTo(160.63, 2);
    expect(line?.rightPx).toBeCloseTo(160.63 + 100, 2);
    expect(line?.heightPx).toBeCloseTo(21.465, 3);
  });

  it("пустой абзац — пустая строка без отрезков", () => {
    const line = pages[1]?.lines[0];
    expect(line?.segments).toEqual([]);
    expect(line?.text).toBe("");
  });
});
