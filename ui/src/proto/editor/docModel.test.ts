import { describe, expect, it } from "vitest";
import { EditorState, TextSelection } from "prosemirror-state";
import { fixtureDocument, PARA_1, PARA_2 } from "../test/fixture";
import { diffDocs, docFromLayout, paragraphInput, paragraphsOf, uuidV4 } from "./docModel";
import { createEditorState, fixParagraphIds, lineBreak, splitParagraph } from "./plugins";
import { paragraphAttrs, schema } from "./schema";
import { DecorationSet } from "prosemirror-view";

function state() {
  return createEditorState(docFromLayout(fixtureDocument()), DecorationSet.empty);
}

/** Позиция внутри абзаца № index (смещение offset в его тексте). */
function posIn(s: EditorState, index: number, offset: number): number {
  let pos = 0;
  s.doc.forEach((_n, o, i) => {
    if (i === index) pos = o + 1 + offset;
  });
  return pos;
}

describe("docFromLayout / paragraphInput", () => {
  it("абзацы ядра переходят в ProseMirror и обратно без потерь", () => {
    const layout = fixtureDocument();
    const doc = docFromLayout(layout);
    const [p1, p2] = paragraphsOf(doc);
    if (!p1 || !p2) throw new Error("нет абзацев");
    const input = paragraphInput(p1);
    expect(input.id).toBe(PARA_1);
    expect(input.align).toBe("justify");
    expect(input.firstLineIndentEmu).toBe(450_000);
    expect(input.runs.map((r) => [r.text, r.fontFamily, r.sizeHalfPt, r.bold, r.italic])).toEqual(
      layout.paragraphs[0]?.runs.map((r) => [r.text, r.fontFamily, r.sizeHalfPt, r.bold, r.italic]),
    );
    // Пустой абзац — один пустой фрагмент со шрифтом абзаца (strut).
    const empty = paragraphInput(p2);
    expect(empty.id).toBe(PARA_2);
    expect(empty.runs).toEqual([
      { text: "", fontFamily: "Arial", sizeHalfPt: 24, bold: false, italic: false },
    ]);
    expect(paragraphAttrs(p2).layoutFamily).toBe("Liberation Sans");
  });
});

describe("diffDocs", () => {
  it("без правок — null", () => {
    const s = state();
    expect(diffDocs("s", s.doc, s.doc)).toBeNull();
  });

  it("ввод в абзац — только этот абзац, порядок не передаётся", () => {
    const s = state();
    const next = s.apply(s.tr.insertText("ж", posIn(s, 0, 3)));
    const patch = diffDocs("s", s.doc, next.doc);
    expect(patch?.upsert.map((p) => p.id)).toEqual([PARA_1]);
    expect(patch?.remove).toEqual([]);
    expect(patch?.order).toBeNull();
    expect(patch?.sessionId).toBe("s");
  });

  it("Enter — изменённый и новый абзац с теми же свойствами, новый порядок", () => {
    let s = state();
    s = s.apply(s.tr.setSelection(TextSelection.create(s.doc, posIn(s, 0, 4))));
    const before = s.doc;
    // Enter редактора (splitBlockAs): свойства абзаца копируются, id — новый.
    splitParagraph(s, (tr) => {
      s = s.apply(tr);
    });
    const [first, second] = paragraphsOf(s.doc);
    expect(second && paragraphAttrs(second).align).toBe(first && paragraphAttrs(first).align);
    const patch = diffDocs("s", before, s.doc);
    expect(patch?.upsert).toHaveLength(2);
    expect(patch?.order).toHaveLength(3);
    const newId = patch?.order?.[1] ?? "";
    expect(newId).not.toBe(PARA_1);
    expect(newId).toMatch(/^[0-9a-f-]{36}$/);
    // Удаление абзаца.
    const tr = s.tr.delete(posIn(s, 1, 0) - 1, posIn(s, 2, 0) - 1);
    const after = s.apply(tr);
    const removal = diffDocs("s", s.doc, after.doc);
    expect(removal?.remove.length).toBeGreaterThan(0);
    expect(removal?.order).toHaveLength(2);
  });
});

describe("Shift+Enter", () => {
  it("вставляет «\\n» внутрь абзаца", () => {
    let s = state();
    s = s.apply(s.tr.setSelection(TextSelection.create(s.doc, posIn(s, 0, 2))));
    lineBreak(s, (tr) => {
      s = s.apply(tr);
    });
    const [p] = paragraphsOf(s.doc);
    expect(p?.textContent.charAt(2)).toBe("\n");
    expect(paragraphsOf(s.doc)).toHaveLength(2);
  });
});

describe("уникальные id абзацев", () => {
  it("пустые и повторяющиеся id заменяются, первый экземпляр сохраняет свой", () => {
    const p = (id: string) => schema.nodes.paragraph.create({ id }, schema.text("а"));
    const doc = schema.nodes.doc.create(null, [p("a"), p("a"), p("")]);
    const s = EditorState.create({ doc });
    const tr = s.tr;
    let n = 0;
    expect(fixParagraphIds(doc, tr, () => `new-${String(++n)}`)).toBe(true);
    const ids = paragraphsOf(tr.doc).map((x) => paragraphAttrs(x).id);
    expect(ids).toEqual(["a", "new-1", "new-2"]);
    expect(fixParagraphIds(tr.doc, s.tr)).toBe(false);
  });

  it("плагин назначает id абзацу из буфера обмена", () => {
    const s = state();
    const pasted = schema.nodes.paragraph.create({ id: "" }, schema.text("вставка"));
    const next = s.apply(s.tr.insert(s.doc.content.size, pasted));
    const ids = paragraphsOf(next.doc).map((x) => paragraphAttrs(x).id);
    expect(ids).toHaveLength(3);
    expect(new Set(ids).size).toBe(3);
    expect(ids[2]).not.toBe("");
  });
});

describe("uuidV4", () => {
  it("формат UUID версии 4", () => {
    const id = uuidV4((b) => b.fill(0xff));
    expect(id).toBe("ffffffff-ffff-4fff-bfff-ffffffffffff");
    expect(uuidV4()).toMatch(
      /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/,
    );
  });
});
