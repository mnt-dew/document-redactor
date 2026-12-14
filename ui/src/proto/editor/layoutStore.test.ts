import { describe, expect, it } from "vitest";
import type { LayoutDelta, PageLayout } from "../../core/types";
import { fixtureDocument, PARA_1, PARA_2 } from "../test/fixture";
import { applyDelta, linesByParagraph, PAGE_GAP_PX, pageStridePx } from "./layoutStore";

function page(index: number, tag: string): PageLayout {
  const base = fixtureDocument().layout.pages[0];
  if (!base) throw new Error("нет страницы");
  return { index, lines: base.lines.map((l) => ({ ...l, paragraphId: tag })) };
}

function delta(changedPages: PageLayout[], pageCount: number): LayoutDelta {
  return {
    changedPages,
    pageCount,
    shapedParagraphs: 1,
    timings: { shapingUs: 1, breakingUs: 1, totalUs: 2 },
  };
}

describe("applyDelta", () => {
  const pages = [page(0, "a"), page(1, "b"), page(2, "c")];

  it("заменяет изменённые страницы по индексу, остальные — те же объекты", () => {
    const next = applyDelta(pages, delta([page(1, "B")], 3));
    expect(next.map((p) => p.lines[0]?.paragraphId)).toEqual(["a", "B", "c"]);
    expect(next[0]).toBe(pages[0]);
    expect(pages[1]?.lines[0]?.paragraphId).toBe("b");
  });

  it("добавляет страницы в конец и удаляет лишние", () => {
    expect(applyDelta(pages, delta([page(3, "d")], 4))).toHaveLength(4);
    const shorter = applyDelta(pages, delta([page(0, "A")], 1));
    expect(shorter.map((p) => p.lines[0]?.paragraphId)).toEqual(["A"]);
  });

  it("разрыв в нумерации — ошибка (состояние разошлось с ядром)", () => {
    expect(() => applyDelta(pages, delta([page(5, "x")], 6))).toThrow();
    expect(() => applyDelta([], delta([], 2))).toThrow();
  });
});

describe("linesByParagraph", () => {
  it("строки по абзацам в координатах ленты страниц", () => {
    const doc = fixtureDocument();
    const map = linesByParagraph(doc.layout.pages, doc.geometry);
    const p1 = map.get(PARA_1) ?? [];
    expect(p1).toHaveLength(2);
    expect(p1[0]?.topPx).toBeCloseTo(720_000 / 9525, 6);
    expect(p1[0]?.offsetPx).toBeCloseTo((1_530_000 - 1_080_000) / 9525, 6);
    expect(p1[0]?.wordSpacingPx).toBeCloseTo(2, 6);
    expect(p1[1]?.topPx).toBeCloseTo(p1[0]?.bottomPx ?? 0, 6);
    // Вторая страница сдвинута на высоту страницы и промежуток.
    const p2 = map.get(PARA_2) ?? [];
    const stride = pageStridePx(doc.geometry);
    expect(stride).toBeCloseTo(10_692_000 / 9525 + PAGE_GAP_PX, 6);
    expect(p2[0]?.page).toBe(1);
    expect(p2[0]?.baselinePx).toBeCloseTo(stride + 890_000 / 9525, 6);
  });
});
