// Модель отрисовки постраничного вида из LayoutResult ядра (прототип P-1, S0-22;
// ADR-0001, вариант C). Чистые функции без DOM: интерфейс ничего не переносит сам, он
// ставит каждую строку туда, куда её поставило ядро, и рисует её текст как есть.
import type {
  LineBox,
  ProtoFont,
  ProtoLayoutDocument,
  ProtoParagraph,
  ProtoRun,
} from "../core/types";

/** 1 CSS px при 96 dpi = 9 525 EMU (crates/layout/src/units.rs). */
export const EMU_PER_CSS_PX = 9525;
/** 1 пт = 12 700 EMU. */
export const EMU_PER_PT = 12700;

export function emuToPx(emu: number): number {
  return emu / EMU_PER_CSS_PX;
}

/** Кегль в полупунктах → CSS px (14 пт = 18,666… px). */
export function halfPtToPx(sizeHalfPt: number): number {
  return (sizeHalfPt * 96) / 144;
}

/** Имя гарнитуры CSS для поставляемого шрифта ядра (см. src/styles/fonts.css). */
export function cssFontFamily(layoutFamily: string): string {
  return `"RDK ${layoutFamily}"`;
}

/** Неразрывный пробел: ядро не растягивает его при выравнивании по ширине (как Word). */
export const NBSP = "\u00A0";

export interface TextStyle {
  fontFamily: string;
  fontSizePx: number;
  bold: boolean;
  italic: boolean;
}

/**
 * Отрезок строки с одним оформлением. `nbsp` — один или несколько U+00A0: CSS применяет
 * `word-spacing` и к ним, поэтому их рисуют с `word-spacing: 0`. `hyphen` — знак «-» при
 * разрыве на мягком переносе.
 */
export interface Segment {
  kind: "text" | "nbsp" | "hyphen";
  text: string;
  style: TextStyle;
}

/** Строка, готовая к отрисовке. Координаты — CSS px от левого верхнего угла страницы. */
export interface RenderLine {
  /** Уникальный ключ строки: «страница:строка». */
  key: string;
  page: number;
  line: number;
  paragraphId: string;
  start: number;
  end: number;
  /** Конец видимой части строки (LineBox.bodyEnd ядра: без висячих пробелов). */
  bodyEnd: number;
  hyphen: boolean;
  leftPx: number;
  topPx: number;
  heightPx: number;
  baselinePx: number;
  /** Правый край строки без висячих пробелов: (xEmu + widthEmu) / 9 525. */
  rightPx: number;
  wordSpacingPx: number;
  /**
   * Шрифт блока строки — strut абзаца из ядра (`ProtoParagraph.strut`). По нему CSS строит
   * базовую линию пустой строки, как ядро (engine.rs, paragraph_strut); null — абзац не найден.
   */
  strut: TextStyle | null;
  segments: Segment[];
  /**
   * Ожидаемый текст строки на экране: текст абзаца [start, bodyEnd) и «-» при `hyphen`.
   * Считается прямо по тексту абзаца, независимо от отрезков (`segments`), — с ним
   * самопроверка сравнивает то, что отрисовано.
   */
  text: string;
}

export interface RenderPage {
  index: number;
  widthPx: number;
  heightPx: number;
  lines: RenderLine[];
}

export interface ParagraphIndex {
  text: string;
  /** Начало каждого фрагмента в тексте абзаца, UTF-16 (строки JS — тоже UTF-16). */
  runStarts: number[];
  runs: ProtoRun[];
  strut: ProtoFont;
}

export function indexParagraph(p: ProtoParagraph): ParagraphIndex {
  const runStarts: number[] = [];
  let text = "";
  for (const run of p.runs) {
    runStarts.push(text.length);
    text += run.text;
  }
  return { text, runStarts, runs: p.runs, strut: p.strut };
}

function styleOf(run: ProtoFont): TextStyle {
  return {
    fontFamily: cssFontFamily(run.layoutFamily),
    fontSizePx: halfPtToPx(run.sizeHalfPt),
    bold: run.bold,
    italic: run.italic,
  };
}

/** Индекс фрагмента, в который попадает позиция `pos` (UTF-16). */
function runAt(index: ParagraphIndex, pos: number): number {
  let found = 0;
  for (let i = 0; i < index.runStarts.length; i++) {
    const start = index.runStarts[i] ?? 0;
    if (start <= pos) found = i;
    else break;
  }
  return found;
}

/** Делит текст на отрезки: обычный текст и группы неразрывных пробелов. */
function splitNbsp(text: string, style: TextStyle, out: Segment[]): void {
  let buf = "";
  let nbsp = false;
  const flush = () => {
    if (buf) out.push({ kind: nbsp ? "nbsp" : "text", text: buf, style });
    buf = "";
  };
  for (const ch of text) {
    const isNbsp = ch === NBSP;
    if (isNbsp !== nbsp) {
      flush();
      nbsp = isNbsp;
    }
    buf += ch;
  }
  flush();
}

/**
 * Отрезки видимой части строки [start, bodyEnd) по фрагментам оформления. Висячие пробелы
 * после `bodyEnd` входят в строку, но не в её ширину (ядро, engine.rs), — их не рисуем.
 */
export function lineSegments(
  index: ParagraphIndex,
  start: number,
  body: number,
  hyphen: boolean,
): Segment[] {
  const out: Segment[] = [];
  for (let i = 0; i < index.runs.length; i++) {
    const run = index.runs[i];
    const runStart = index.runStarts[i] ?? 0;
    if (!run) continue;
    const runEnd = runStart + run.text.length;
    const a = Math.max(start, runStart);
    const b = Math.min(body, runEnd);
    if (a < b) splitNbsp(index.text.slice(a, b), styleOf(run), out);
  }
  if (hyphen && index.runs.length > 0) {
    // Дефис — тем же начертанием, что и последний символ строки, то есть мягкий перенос
    // (engine.rs, hyphen_units); на границе фрагментов — предыдущий фрагмент.
    const run = index.runs[runAt(index, Math.max(start, body - 1))];
    if (run) out.push({ kind: "hyphen", text: "-", style: styleOf(run) });
  }
  return out;
}

function renderLine(
  box: LineBox,
  page: number,
  line: number,
  index: ParagraphIndex | undefined,
): RenderLine {
  const segments = index ? lineSegments(index, box.start, box.bodyEnd, box.hyphen) : [];
  const source = index ? index.text.slice(box.start, box.bodyEnd) : "";
  return {
    key: `${String(page)}:${String(line)}`,
    page,
    line,
    paragraphId: box.paragraphId,
    start: box.start,
    end: box.end,
    bodyEnd: box.bodyEnd,
    hyphen: box.hyphen,
    leftPx: emuToPx(box.xEmu),
    topPx: emuToPx(box.topEmu),
    heightPx: emuToPx(box.heightEmu),
    baselinePx: emuToPx(box.baselineEmu),
    rightPx: emuToPx(box.xEmu + box.widthEmu),
    wordSpacingPx: emuToPx(box.extraWordSpacingEmu),
    strut: index ? styleOf(index.strut) : null,
    segments,
    text: box.hyphen ? `${source}-` : source,
  };
}

/**
 * Страницы для отрисовки. Не зависит от масштаба: масштаб (K6) меняет только
 * преобразование страницы, переносы и позиции строк остаются как в LayoutResult.
 */
export function buildPages(doc: ProtoLayoutDocument): RenderPage[] {
  const paragraphs = new Map<string, ParagraphIndex>();
  for (const p of doc.paragraphs) paragraphs.set(p.id, indexParagraph(p));
  const widthPx = emuToPx(doc.geometry.widthEmu);
  const heightPx = emuToPx(doc.geometry.heightEmu);
  return doc.layout.pages.map((page) => ({
    index: page.index,
    widthPx,
    heightPx,
    lines: page.lines.map((box, i) =>
      renderLine(box, page.index, i, paragraphs.get(box.paragraphId)),
    ),
  }));
}
