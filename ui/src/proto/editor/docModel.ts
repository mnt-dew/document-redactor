// Преобразования «документ ProseMirror ↔ абзацы ядра» (S0-23; ADR-0001, вариант C1).
// Чистые функции без DOM.
import type { Mark, Node as PmNode } from "prosemirror-model";
import type { LayoutPatch, ParagraphInput, ProtoLayoutDocument, RunInput } from "../../core/types";
import { paragraphAttrs, schema } from "./schema";

/** Документ ProseMirror из ответа proto_layout_open. */
export function docFromLayout(doc: ProtoLayoutDocument): PmNode {
  const paragraphs = doc.paragraphs.map((p) => {
    // Шрифт абзаца — первого фрагмента, у пустого абзаца — strut (у корпуса шрифт абзаца
    // одинаков во всех фрагментах).
    const font = p.runs[0] ?? p.strut;
    const attrs = {
      id: p.id,
      align: p.align,
      firstLineIndentEmu: p.firstLineIndentEmu,
      lineSpacing240: p.lineSpacing240,
      spaceBeforeEmu: p.spaceBeforeEmu,
      spaceAfterEmu: p.spaceAfterEmu,
      fontFamily: font.fontFamily,
      layoutFamily: font.layoutFamily,
      sizeHalfPt: font.sizeHalfPt,
    };
    const content = p.runs
      .filter((r) => r.text.length > 0)
      .map((r) => {
        const marks: Mark[] = [];
        if (r.bold) marks.push(schema.marks.bold.create());
        if (r.italic) marks.push(schema.marks.italic.create());
        return schema.text(r.text, marks);
      });
    return schema.nodes.paragraph.create(attrs, content);
  });
  return schema.nodes.doc.create(null, paragraphs);
}

function hasMark(marks: readonly Mark[], name: "bold" | "italic"): boolean {
  return marks.some((m) => m.type.name === name);
}

/**
 * ParagraphInput абзаца: фрагменты — текстовые узлы со шрифтом абзаца и марками. Пустой
 * абзац — один пустой фрагмент со шрифтом абзаца: по нему ядро считает высоту пустой строки.
 */
export function paragraphInput(node: PmNode): ParagraphInput {
  const a = paragraphAttrs(node);
  const runs: RunInput[] = [];
  node.forEach((child) => {
    const text = child.text ?? "";
    if (!text) return;
    runs.push({
      text,
      fontFamily: a.fontFamily,
      sizeHalfPt: a.sizeHalfPt,
      bold: hasMark(child.marks, "bold"),
      italic: hasMark(child.marks, "italic"),
    });
  });
  if (runs.length === 0) {
    runs.push({
      text: "",
      fontFamily: a.fontFamily,
      sizeHalfPt: a.sizeHalfPt,
      bold: false,
      italic: false,
    });
  }
  return {
    id: a.id,
    runs,
    align: a.align,
    firstLineIndentEmu: a.firstLineIndentEmu,
    lineSpacing240: a.lineSpacing240,
    spaceBeforeEmu: a.spaceBeforeEmu,
    spaceAfterEmu: a.spaceAfterEmu,
  };
}

/** Абзацы документа по порядку. */
export function paragraphsOf(doc: PmNode): PmNode[] {
  const out: PmNode[] = [];
  doc.forEach((child) => {
    out.push(child);
  });
  return out;
}

/**
 * Изменения между документом, который уже знает ядро (`sent`), и текущим (`current`).
 * Неизменённые абзацы ProseMirror переиспользует как те же объекты, поэтому сравнение —
 * по ссылке, а при совпадении ссылок — бесплатно. Порядок передаётся, только если изменился
 * состав или порядок абзацев. `null` — изменений нет.
 */
export function diffDocs(sessionId: string, sent: PmNode, current: PmNode): LayoutPatch | null {
  const before = new Map<string, PmNode>();
  const beforeOrder: string[] = [];
  sent.forEach((p) => {
    const id = paragraphAttrs(p).id;
    before.set(id, p);
    beforeOrder.push(id);
  });
  const upsert: ParagraphInput[] = [];
  const order: string[] = [];
  const seen = new Set<string>();
  current.forEach((p) => {
    const id = paragraphAttrs(p).id;
    order.push(id);
    seen.add(id);
    const old = before.get(id);
    if (old !== p && !old?.eq(p)) upsert.push(paragraphInput(p));
  });
  const remove = beforeOrder.filter((id) => !seen.has(id));
  const sameOrder =
    order.length === beforeOrder.length && order.every((id, i) => id === beforeOrder[i]);
  if (upsert.length === 0 && remove.length === 0 && sameOrder) return null;
  return { sessionId, upsert, remove, order: sameOrder ? null : order };
}

/** UUID v4 из crypto.getRandomValues (randomUUID есть только в защищённом контексте). */
export function uuidV4(
  random: (bytes: Uint8Array<ArrayBuffer>) => void = (b) => crypto.getRandomValues(b),
): string {
  const b = new Uint8Array(16);
  random(b);
  b[6] = ((b[6] ?? 0) & 0x0f) | 0x40;
  b[8] = ((b[8] ?? 0) & 0x3f) | 0x80;
  const hex = Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}
