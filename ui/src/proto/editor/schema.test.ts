import { describe, expect, it } from "vitest";
import { DOMParser as PmDOMParser } from "prosemirror-model";
import { DEFAULT_PARAGRAPH, intAttr, parseParagraphAttrs, schema } from "./schema";
import { paragraphsOf } from "./docModel";
import { paragraphAttrs } from "./schema";

function dataset(values: Record<string, string>): DOMStringMap {
  const p = document.createElement("p");
  for (const [k, v] of Object.entries(values)) p.dataset[k] = v;
  return p.dataset;
}

describe("атрибуты абзаца из буфера обмена", () => {
  it("допустимые значения переносятся, id всегда новый", () => {
    const a = parseParagraphAttrs(
      dataset({
        id: "00000000-0000-4000-8000-000000000001",
        align: "center",
        indent: "0",
        spacing: "360",
        before: "152400",
        after: "0",
        font: "Arial",
        layoutFont: "Liberation Sans",
        size: "24",
      }),
    );
    expect(a).toEqual({
      id: "",
      align: "center",
      firstLineIndentEmu: 0,
      lineSpacing240: 360,
      spaceBeforeEmu: 152_400,
      spaceAfterEmu: 0,
      fontFamily: "Arial",
      layoutFamily: "Liberation Sans",
      sizeHalfPt: 24,
    });
  });

  it("значения вне диапазонов ядра — по умолчанию (иначе раскладка остановилась бы)", () => {
    const a = parseParagraphAttrs(
      dataset({
        id: "x".repeat(500),
        align: "middle",
        indent: "99999999",
        spacing: "0",
        before: "-1",
        after: "1.5",
        font: "F".repeat(300),
        size: "1",
      }),
    );
    expect(a).toEqual(DEFAULT_PARAGRAPH);
    expect(intAttr("", 0, 10, 7)).toBe(7);
    expect(intAttr(" 5", 0, 10, 7)).toBe(5);
  });

  it("гарнитура только из поставляемых: CSS через кавычку не дописывается", () => {
    const a = parseParagraphAttrs(
      dataset({ layoutFont: 'PT Astra Serif"; background: url(x); "' }),
    );
    expect(a.layoutFamily).toBe(DEFAULT_PARAGRAPH.layoutFamily);
  });

  it("разбор HTML вставки: абзац с атрибутами получает проверенные значения", () => {
    const html = document.createElement("div");
    html.innerHTML = '<p data-id="dup" data-spacing="99999" data-layout-font="Comic">а</p><p>б</p>';
    const doc = PmDOMParser.fromSchema(schema).parse(html);
    const attrs = paragraphsOf(doc).map(paragraphAttrs);
    expect(attrs.map((a) => a.id)).toEqual(["", ""]);
    expect(attrs[0]?.lineSpacing240).toBe(DEFAULT_PARAGRAPH.lineSpacing240);
    expect(attrs[0]?.layoutFamily).toBe(DEFAULT_PARAGRAPH.layoutFamily);
  });
});
