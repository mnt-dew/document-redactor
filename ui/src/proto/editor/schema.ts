// Минимальная схема ProseMirror прототипа редактора (S0-23; ADR-0001, вариант C1):
// doc / paragraph / text, марки bold и italic. Свойства абзаца и его шрифт — атрибуты абзаца:
// из них интерфейс собирает ParagraphInput для ядра. Принудительный разрыв строки
// (Shift+Enter) — символ «\n» в тексте абзаца, как в раскладке ядра.
//
// toDOM не ставит атрибут style: стили задают только декорации через CSSOM (element.style),
// чтобы не требовать 'unsafe-inline' в CSP (ADR-0003 п. 6).
import { Schema, type Node as PmNode } from "prosemirror-model";
import type { Align } from "../../core/types";

/** Атрибуты абзаца. Значения по умолчанию — профиль ГОСТ (ТЗ 9): по ширине, 1,25 см, TNR 14. */
export interface ParagraphAttrs {
  /** UUID абзаца; пусто — назначит плагин уникальных id (вставка из буфера). */
  id: string;
  align: Align;
  firstLineIndentEmu: number;
  lineSpacing240: number;
  spaceBeforeEmu: number;
  spaceAfterEmu: number;
  /** Имя шрифта из документа (как RunInput.fontFamily). */
  fontFamily: string;
  /** Поставляемая гарнитура после подстановки ядром (ADR-0002) — для CSS. */
  layoutFamily: string;
  sizeHalfPt: number;
}

export const DEFAULT_PARAGRAPH: ParagraphAttrs = {
  id: "",
  align: "justify",
  firstLineIndentEmu: 450_000,
  lineSpacing240: 240,
  spaceBeforeEmu: 0,
  spaceAfterEmu: 0,
  fontFamily: "Times New Roman",
  layoutFamily: "PT Astra Serif",
  sizeHalfPt: 28,
};

const ALIGNS: readonly Align[] = ["left", "center", "right", "justify"];

function isAlign(v: string | undefined): v is Align {
  return v !== undefined && (ALIGNS as readonly string[]).includes(v);
}

function intAttr(v: string | undefined, fallback: number): number {
  const n = Number(v);
  return v !== undefined && Number.isInteger(n) ? n : fallback;
}

export const schema = new Schema({
  nodes: {
    doc: { content: "paragraph+" },
    paragraph: {
      content: "text*",
      marks: "_",
      // «\n» (Shift+Enter) и пробелы сохраняются как есть.
      whitespace: "pre",
      attrs: {
        id: { default: DEFAULT_PARAGRAPH.id },
        align: { default: DEFAULT_PARAGRAPH.align },
        firstLineIndentEmu: { default: DEFAULT_PARAGRAPH.firstLineIndentEmu },
        lineSpacing240: { default: DEFAULT_PARAGRAPH.lineSpacing240 },
        spaceBeforeEmu: { default: DEFAULT_PARAGRAPH.spaceBeforeEmu },
        spaceAfterEmu: { default: DEFAULT_PARAGRAPH.spaceAfterEmu },
        fontFamily: { default: DEFAULT_PARAGRAPH.fontFamily },
        layoutFamily: { default: DEFAULT_PARAGRAPH.layoutFamily },
        sizeHalfPt: { default: DEFAULT_PARAGRAPH.sizeHalfPt },
      },
      parseDOM: [
        {
          tag: "p",
          getAttrs(dom) {
            const d = dom.dataset;
            const align = d["align"];
            return {
              // id из буфера обмена может повторять существующий — уникальность
              // восстанавливает плагин (uniqueIds.ts).
              id: d["id"] ?? "",
              align: isAlign(align) ? align : DEFAULT_PARAGRAPH.align,
              firstLineIndentEmu: intAttr(d["indent"], DEFAULT_PARAGRAPH.firstLineIndentEmu),
              lineSpacing240: intAttr(d["spacing"], DEFAULT_PARAGRAPH.lineSpacing240),
              spaceBeforeEmu: intAttr(d["before"], DEFAULT_PARAGRAPH.spaceBeforeEmu),
              spaceAfterEmu: intAttr(d["after"], DEFAULT_PARAGRAPH.spaceAfterEmu),
              fontFamily: d["font"] ?? DEFAULT_PARAGRAPH.fontFamily,
              layoutFamily: d["layoutFont"] ?? DEFAULT_PARAGRAPH.layoutFamily,
              sizeHalfPt: intAttr(d["size"], DEFAULT_PARAGRAPH.sizeHalfPt),
            };
          },
        },
      ],
      toDOM(node) {
        const a = paragraphAttrs(node);
        return [
          "p",
          {
            class: "pl-para",
            "data-id": a.id,
            "data-align": a.align,
            "data-indent": String(a.firstLineIndentEmu),
            "data-spacing": String(a.lineSpacing240),
            "data-before": String(a.spaceBeforeEmu),
            "data-after": String(a.spaceAfterEmu),
            "data-font": a.fontFamily,
            "data-layout-font": a.layoutFamily,
            "data-size": String(a.sizeHalfPt),
          },
          0,
        ];
      },
    },
    text: {},
  },
  marks: {
    bold: {
      parseDOM: [
        { tag: "strong" },
        { tag: "b" },
        {
          style: "font-weight",
          getAttrs: (v) => (/^(bold(er)?|[5-9]\d\d)$/.test(v) ? null : false),
        },
      ],
      toDOM: () => ["strong", 0],
    },
    italic: {
      parseDOM: [{ tag: "i" }, { tag: "em" }, { style: "font-style=italic" }],
      toDOM: () => ["em", 0],
    },
  },
});

/** Атрибуты абзаца с проверкой типов. */
export function paragraphAttrs(node: PmNode): ParagraphAttrs {
  const a = node.attrs as Partial<Record<keyof ParagraphAttrs, unknown>>;
  const str = (v: unknown, f: string) => (typeof v === "string" ? v : f);
  const num = (v: unknown, f: number) => (typeof v === "number" ? v : f);
  const align = typeof a.align === "string" && isAlign(a.align) ? a.align : DEFAULT_PARAGRAPH.align;
  return {
    id: str(a.id, ""),
    align,
    firstLineIndentEmu: num(a.firstLineIndentEmu, DEFAULT_PARAGRAPH.firstLineIndentEmu),
    lineSpacing240: num(a.lineSpacing240, DEFAULT_PARAGRAPH.lineSpacing240),
    spaceBeforeEmu: num(a.spaceBeforeEmu, DEFAULT_PARAGRAPH.spaceBeforeEmu),
    spaceAfterEmu: num(a.spaceAfterEmu, DEFAULT_PARAGRAPH.spaceAfterEmu),
    fontFamily: str(a.fontFamily, DEFAULT_PARAGRAPH.fontFamily),
    layoutFamily: str(a.layoutFamily, DEFAULT_PARAGRAPH.layoutFamily),
    sizeHalfPt: num(a.sizeHalfPt, DEFAULT_PARAGRAPH.sizeHalfPt),
  };
}
