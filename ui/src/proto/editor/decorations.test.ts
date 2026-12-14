import { describe, expect, it } from "vitest";
import type { Node as PmNode } from "prosemirror-model";
import { fixtureDocument, PARA_1, PARA_2 } from "../test/fixture";
import { TextSelection } from "prosemirror-state";
import {
  buildDecorations,
  DecorationUpdater,
  paragraphSpec,
  updateDecorations,
} from "./decorations";
import { createEditorState, layoutKey, splitParagraph } from "./plugins";
import { docFromLayout, paragraphsOf } from "./docModel";
import { linesByParagraph, pageStridePx } from "./layoutStore";
import { paragraphAttrs } from "./schema";

function setup() {
  const layout = fixtureDocument();
  const doc = docFromLayout(layout);
  const lines = linesByParagraph(layout.layout.pages, layout.geometry);
  return { layout, doc, lines };
}

function nodeAt(doc: PmNode, index: number): { node: PmNode; pos: number } {
  let pos = 0;
  for (let i = 0; i < index; i++) pos += doc.child(i).nodeSize;
  return { node: doc.child(index), pos };
}

describe("paragraphSpec", () => {
  it("разрывы строк, распорки, дефис и word-spacing из LineBox", () => {
    const { doc, lines } = setup();
    const { node, pos } = nodeAt(doc, 0);
    const own = lines.get(PARA_1);
    const spec = paragraphSpec(pos, node, own, 0);
    expect(spec.topPx).toBeCloseTo(720_000 / 9525, 6);
    expect(spec.lineHeightPx).toBeCloseTo(204_452 / 9525, 6);
    expect(spec.font).toMatchObject({ family: '"RDK PT Astra Serif"', bold: false });
    // Первая строка — без <br>, с отступом и распоркой до базовой линии.
    expect(spec.breaks).toHaveLength(2);
    const [b0, b1] = spec.breaks;
    expect(b0).toMatchObject({ pos: pos + 1, br: false });
    expect(b0?.offsetPx).toBeCloseTo(450_000 / 9525, 6);
    expect(b0?.risePx).toBeCloseTo((890_000 - 720_000) / 9525, 6);
    // Вторая строка: <br>, распорка от низа первой строки до своей базовой линии.
    expect(b1).toMatchObject({ pos: pos + 1 + 25, br: true, offsetPx: 0 });
    expect(b1?.risePx).toBeCloseTo((1_094_452 - (720_000 + 204_452)) / 9525, 6);
    // Дефис на мягком переносе — жирным, как символ перед ним.
    expect(spec.hyphens).toHaveLength(1);
    expect(spec.hyphens[0]?.pos).toBe(pos + 1 + 25);
    expect(spec.hyphens[0]?.marks.map((m) => m.type.name)).toEqual(["bold"]);
    // word-spacing только у первой строки и не на U+00A0 («Цена 3·500·000 руб. пред~»).
    expect(spec.spacing.map((s) => [s.from - pos - 1, s.to - pos - 1])).toEqual([
      [0, 6],
      [7, 10],
      [11, 25],
    ]);
    expect(spec.spacing[0]?.wordSpacingPx).toBeCloseTo(2, 6);
  });

  it("пустая строка получает шрифт из LineBox.emptyFont", () => {
    const { doc, lines } = setup();
    const { node, pos } = nodeAt(doc, 1);
    const spec = paragraphSpec(pos, node, lines.get(PARA_2), 0);
    expect(spec.breaks[0]?.emptyFont).toEqual({
      family: '"RDK Liberation Sans"',
      sizePx: 16,
      bold: false,
      italic: true,
    });
    expect(spec.topPx).toBeCloseTo(pageStridePx(fixtureDocument().geometry) + 720_000 / 9525, 6);
  });

  it("абзац без раскладки (новый) — временный верх, без разрывов", () => {
    const { doc } = setup();
    const { node, pos } = nodeAt(doc, 0);
    const spec = paragraphSpec(pos, node, undefined, 123);
    expect(spec.topPx).toBe(123);
    expect(spec.breaks).toEqual([]);
    expect(spec.lineHeightPx).toBeGreaterThan(0);
  });
});

describe("buildDecorations / updateDecorations", () => {
  it("для всех абзацев — декорации узла и разрывов", () => {
    const { doc, lines } = setup();
    const set = buildDecorations(doc, lines);
    // 2 узла + 3 разрыва + 1 дефис + 3 word-spacing.
    expect(set.find()).toHaveLength(9);
  });

  it("перестраиваются только изменённые и свежие абзацы", () => {
    const { doc, lines } = setup();
    const previous = buildDecorations(doc, lines);
    const first = paragraphsOf(doc)[0];
    if (!first) throw new Error("нет абзаца");
    const end = first.nodeSize;
    // Новая раскладка без строк первого абзаца.
    const without = new Map(lines);
    without.delete(PARA_1);
    // Абзац не в списке изменённых — декорации те же (тот же объект набора).
    expect(updateDecorations(doc, without, new Set([PARA_2]), () => true, previous)).not.toBe(
      previous,
    );
    expect(updateDecorations(doc, without, new Set(), () => true, previous)).toBe(previous);
    // Устаревший абзац сохраняет прежние декорации.
    const stale = updateDecorations(
      doc,
      without,
      new Set([PARA_1]),
      (id) => id !== PARA_1,
      previous,
    );
    expect(stale.find(0, end).filter((d) => d.to <= end)).toHaveLength(7);
    // Свежий — перестроен: без строк остаётся только временная декорация узла.
    const rebuilt = updateDecorations(doc, without, new Set([PARA_1]), () => true, previous);
    expect(rebuilt.find(0, end).filter((d) => d.to <= end)).toHaveLength(1);
    expect(paragraphAttrs(first).id).toBe(PARA_1);
  });

  it("абзац, который только сдвинулся, получает новую декорацию узла, виджеты — прежние", () => {
    const { doc, lines } = setup();
    const previous = buildDecorations(doc, lines);
    const { node, pos } = nodeAt(doc, 0);
    const end = pos + node.nodeSize;
    const own = (set: typeof previous) => set.find(pos, end).filter((d) => d.to <= end);
    // Строка добавилась выше: все строки абзаца ниже на 20 px.
    const shifted = new Map(lines);
    shifted.set(
      PARA_1,
      (lines.get(PARA_1) ?? []).map((l) => ({
        ...l,
        topPx: l.topPx + 20,
        baselinePx: l.baselinePx + 20,
        bottomPx: l.bottomPx + 20,
      })),
    );
    const next = updateDecorations(doc, shifted, new Set([PARA_1]), () => true, previous);
    const before = own(previous);
    const after = own(next);
    expect(after).toHaveLength(before.length);
    const isNode = (d: (typeof before)[number]) => d.from === pos && d.to === end;
    // Виджеты и word-spacing — прежние (те же функции toDOM: ProseMirror их не перерисует;
    // find() копирует декорации, поэтому сравнение по содержимому).
    expect(after.filter((d) => !isNode(d))).toEqual(before.filter((d) => !isNode(d)));
    const top = (d: (typeof before)[number] | undefined) =>
      (d as unknown as { type: { attrs: { style: string } } } | undefined)?.type.attrs.style;
    expect(top(after.find(isNode))).not.toBe(top(before.find(isNode)));
    // Если изменились и переносы, абзац перестраивается полностью.
    const moved = new Map(shifted);
    moved.set(
      PARA_1,
      (shifted.get(PARA_1) ?? []).map((l) => ({ ...l, offsetPx: l.offsetPx + 1 })),
    );
    const rebuilt = own(updateDecorations(doc, moved, new Set([PARA_1]), () => true, previous));
    expect(rebuilt.filter((d) => !isNode(d))).not.toEqual(before.filter((d) => !isNode(d)));
  });

  it("новый абзац без раскладки встаёт под предыдущим, а не в начало документа", () => {
    const { doc, lines } = setup();
    let state = createEditorState(doc, buildDecorations(doc, lines), () => lines);
    // Enter в конце второго абзаца.
    state = state.apply(state.tr.setSelection(TextSelection.atEnd(state.doc)));
    splitParagraph(state, (tr) => {
      state = state.apply(tr);
    });
    const set = layoutKey.getState(state);
    const paras = paragraphsOf(state.doc);
    expect(paras).toHaveLength(3);
    const third = paras[2];
    if (!set || !third) throw new Error("нет декораций");
    const from = state.doc.content.size - third.nodeSize;
    const node = set.find(from, state.doc.content.size).find((d) => d.from === from);
    const bottom2 = (lines.get(PARA_2) ?? []).at(-1)?.bottomPx ?? 0;
    const spec = node?.spec as { bottomPx: number } | undefined;
    expect(spec?.bottomPx).toBeGreaterThan(bottom2);
  });
});

describe("DecorationUpdater", () => {
  it("устаревший абзац перерисовывается в следующем ответе, даже без его страницы", () => {
    const { doc, lines, layout } = setup();
    const previous = buildDecorations(doc, lines);
    const first = paragraphsOf(doc)[0];
    if (!first) throw new Error("нет абзаца");
    const end = first.nodeSize;
    const own = (set: ReturnType<typeof buildDecorations>) =>
      set.find(0, end).filter((d) => d.to <= end).length;
    // Новая раскладка без строк первого абзаца (видна, только когда его перерисуют).
    const without = new Map(lines);
    without.delete(PARA_1);
    const updater = new DecorationUpdater();
    const page0 = layout.layout.pages[0];
    if (!page0) throw new Error("нет страницы");
    // Ответ 1: страница абзаца изменилась, но абзац устарел — пропущен и запомнен.
    const s1 = updater.apply(doc, without, [page0], (id) => id !== PARA_1, previous);
    expect(own(s1)).toBe(7);
    expect([...updater.pending]).toEqual([PARA_1]);
    // Ответ 2: изменённых страниц нет, абзац уже свежий — всё равно перерисован.
    const s2 = updater.apply(doc, without, [], () => true, s1);
    expect(own(s2)).toBe(1);
    expect(updater.pending.size).toBe(0);
  });
});
