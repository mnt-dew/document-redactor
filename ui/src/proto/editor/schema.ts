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

/**
 * Целое из атрибута DOM в диапазоне [min, max]; иначе — значение по умолчанию. Диапазоны —
 * как в ParagraphInput::validate ядра (crates/layout/src/types.rs) для профиля ГОСТ: значение
 * вне диапазона остановило бы раскладку ошибкой invalid_argument.
 */
export function intAttr(v: string | undefined, min: number, max: number, fallback: number): number {
  const n = Number(v);
  return v !== undefined && v.trim() !== "" && Number.isInteger(n) && n >= min && n <= max
    ? n
    : fallback;
}

/** Границы атрибутов абзаца (профиль ГОСТ: A4, поля 30/10/20/20 мм). */
export const ATTR_LIMITS = {
  /** Выступ — не левее края листа (левое поле 30 мм), отступ — меньше ширины текста 170 мм. */
  firstLineIndentEmu: [-1_080_000, 6_119_999],
  lineSpacing240: [1, 2400],
  /** От 0 до высоты страницы A4. */
  spaceEmu: [0, 10_692_000],
  sizeHalfPt: [2, 3276],
} as const;

/** Наибольшая длина имени шрифта (как в ядре). */
const MAX_FONT_NAME = 256;

/**
 * Поставляемые гарнитуры (ADR-0002, src/styles/fonts.css). Гарнитура попадает в CSS, поэтому
 * из DOM (буфера обмена) принимается только имя из этого списка.
 */
export const LAYOUT_FAMILIES: readonly string[] = [
  "PT Astra Serif",
  "Liberation Sans",
  "Liberation Mono",
];

/**
 * Атрибуты абзаца из DOM (вставка из буфера обмена, в том числе из другого приложения).
 * id всегда новый (пустой — его назначит плагин уникальных id в plugins.ts); числа — только в
 * допустимых диапазонах; гарнитура — только из списка поставляемых.
 */
export function parseParagraphAttrs(d: DOMStringMap): ParagraphAttrs {
  const align = d["align"];
  const font = d["font"];
  const layoutFont = d["layoutFont"];
  const [indMin, indMax] = ATTR_LIMITS.firstLineIndentEmu;
  const [lsMin, lsMax] = ATTR_LIMITS.lineSpacing240;
  const [spMin, spMax] = ATTR_LIMITS.spaceEmu;
  const [szMin, szMax] = ATTR_LIMITS.sizeHalfPt;
  return {
    id: "",
    align: isAlign(align) ? align : DEFAULT_PARAGRAPH.align,
    firstLineIndentEmu: intAttr(d["indent"], indMin, indMax, DEFAULT_PARAGRAPH.firstLineIndentEmu),
    lineSpacing240: intAttr(d["spacing"], lsMin, lsMax, DEFAULT_PARAGRAPH.lineSpacing240),
    spaceBeforeEmu: intAttr(d["before"], spMin, spMax, DEFAULT_PARAGRAPH.spaceBeforeEmu),
    spaceAfterEmu: intAttr(d["after"], spMin, spMax, DEFAULT_PARAGRAPH.spaceAfterEmu),
    fontFamily: font && font.length <= MAX_FONT_NAME ? font : DEFAULT_PARAGRAPH.fontFamily,
    layoutFamily:
      layoutFont && LAYOUT_FAMILIES.includes(layoutFont)
        ? layoutFont
        : DEFAULT_PARAGRAPH.layoutFamily,
    sizeHalfPt: intAttr(d["size"], szMin, szMax, DEFAULT_PARAGRAPH.sizeHalfPt),
  };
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
          getAttrs: (dom) => ({ ...parseParagraphAttrs(dom.dataset) }),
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
