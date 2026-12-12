// Декорации ProseMirror из раскладки ядра (S0-23; ADR-0001, вариант C1). Браузер ничего не
// переносит сам (white-space: pre): разрывы строк — виджеты на позициях из LineBox, межсловный
// интервал выравнивания по ширине — inline-декорации с word-spacing, положение абзаца на
// ленте страниц — декорация узла (position: absolute; top).
//
// Вертикаль строки: виджет в начале строки содержит пустой inline-block («распорку»), нижний
// край которого стоит на базовой линии. Его высота — расстояние от низа предыдущей строки
// (у первой строки — от её верха) до базовой линии этой строки по раскладке ядра. Так между
// строками и через разрыв страницы получается ровно тот промежуток, что в ядре, без
// накопления ошибки по документу (каждый абзац позиционирован от верха ленты).
//
// Все стили — через CSSOM: style декораций ProseMirror применяет как element.style.cssText,
// виджеты создаются document.createElement и получают стиль через element.style. Атрибутов
// style в разметке нет, поэтому 'unsafe-inline' для этого не нужен (ADR-0003 п. 6).
import type { Mark, Node as PmNode } from "prosemirror-model";
import { Decoration, DecorationSet } from "prosemirror-view";
import type { LineFont } from "../../core/types";
import { cssFontFamily, emuToPx, halfPtToPx, NBSP } from "../layoutModel";
import type { PlacedLine } from "./layoutStore";
import { paragraphAttrs } from "./schema";

/** Символы принудительного разрыва строки (как is_forced_break в engine.rs). */
export const FORCED_BREAKS: ReadonlySet<string> = new Set([
  "\n",
  "\r",
  "\u000B",
  "\u000C",
  "\u0085",
  " ",
  " ",
]);

/** Шрифт CSS. */
export interface CssFont {
  family: string;
  sizePx: number;
  bold: boolean;
  italic: boolean;
}

export function fontCss(f: CssFont): string {
  return (
    `font-family:${f.family};font-size:${String(f.sizePx)}px;` +
    `font-weight:${f.bold ? "700" : "400"};font-style:${f.italic ? "italic" : "normal"}`
  );
}

function lineFont(f: LineFont): CssFont {
  return {
    family: cssFontFamily(f.layoutFamily),
    sizePx: halfPtToPx(f.sizeHalfPt),
    bold: f.bold,
    italic: f.italic,
  };
}

/** Число в стиле: без лишних знаков, но с точностью до 1/1000 px. */
function px(v: number): string {
  return `${String(Math.round(v * 1000) / 1000)}px`;
}

/** Описание виджета начала строки (чистые данные — для тестов и ключа сравнения). */
export interface BreakSpec {
  /** Позиция в документе. */
  pos: number;
  /** Нужен ли разрыв `<br>` (не у первой строки и не после «\n» — его ломает сам браузер). */
  br: boolean;
  /** Отступ строки от левого поля (абзацный отступ, центр, правый край). */
  offsetPx: number;
  /** Высота распорки: от низа предыдущей строки до базовой линии этой. */
  risePx: number;
  /** Шрифт пустой строки (LineBox.emptyFont). */
  emptyFont: CssFont | null;
}

export interface WordSpacingSpec {
  from: number;
  to: number;
  wordSpacingPx: number;
}

export interface ParagraphSpec {
  pos: number;
  end: number;
  topPx: number;
  lineHeightPx: number;
  font: CssFont;
  breaks: BreakSpec[];
  hyphens: { pos: number; marks: readonly Mark[] }[];
  spacing: WordSpacingSpec[];
}

/** Strut абзаца: шрифт абзаца с начертанием первого фрагмента с текстом (paragraph_strut). */
export function strutFont(node: PmNode): CssFont {
  const a = paragraphAttrs(node);
  let bold = false;
  let italic = false;
  const first = node.firstChild;
  if (first) {
    bold = first.marks.some((m) => m.type.name === "bold");
    italic = first.marks.some((m) => m.type.name === "italic");
  }
  return { family: cssFontFamily(a.layoutFamily), sizePx: halfPtToPx(a.sizeHalfPt), bold, italic };
}

/**
 * Высота строки абзаца без раскладки (новый абзац до ответа ядра): кегль × 1,15 × интервал.
 * Только для временного положения, пока ядро не ответило.
 */
function provisionalLineHeight(node: PmNode): number {
  const a = paragraphAttrs(node);
  return (halfPtToPx(a.sizeHalfPt) * 1.15 * a.lineSpacing240) / 240;
}

/**
 * Данные декораций абзаца. `pos` — позиция абзаца в документе, `lines` — его строки из
 * раскладки (того же текста), `fallbackTopPx` — верх, если строк нет.
 */
export function paragraphSpec(
  pos: number,
  node: PmNode,
  lines: readonly PlacedLine[] | undefined,
  fallbackTopPx: number,
): ParagraphSpec {
  const text = node.textContent;
  const font = strutFont(node);
  const base = pos + 1;
  const spec: ParagraphSpec = {
    pos,
    end: pos + node.nodeSize,
    topPx: fallbackTopPx,
    lineHeightPx: provisionalLineHeight(node),
    font,
    breaks: [],
    hyphens: [],
    spacing: [],
  };
  const first = lines?.[0];
  if (!lines || !first) return spec;
  spec.topPx = first.topPx;
  spec.lineHeightPx = first.heightPx;
  let prevBottom = first.topPx;
  let prevEnd = -1;
  lines.forEach((line, i) => {
    const { box } = line;
    const afterForced = prevEnd > 0 && FORCED_BREAKS.has(text.charAt(prevEnd - 1));
    spec.breaks.push({
      pos: base + box.start,
      br: i > 0 && !afterForced,
      offsetPx: line.offsetPx,
      risePx: line.baselinePx - prevBottom,
      emptyFont: box.emptyFont ? lineFont(box.emptyFont) : null,
    });
    if (box.hyphen && box.bodyEnd > 0) {
      const at = node.childAfter(box.bodyEnd - 1);
      spec.hyphens.push({ pos: base + box.bodyEnd, marks: at.node?.marks ?? [] });
    }
    if (line.wordSpacingPx !== 0) {
      // Неразрывный пробел ядро не растягивает, а CSS растянул бы: его не оборачиваем.
      let from = box.start;
      for (let k = box.start; k <= box.bodyEnd; k++) {
        if (k === box.bodyEnd || text.charAt(k) === NBSP) {
          if (k > from) {
            spec.spacing.push({
              from: base + from,
              to: base + k,
              wordSpacingPx: line.wordSpacingPx,
            });
          }
          from = k + 1;
        }
      }
    }
    prevBottom = line.bottomPx;
    prevEnd = box.end;
  });
  return spec;
}

/** Нижний край абзаца (для временного положения следующего абзаца без раскладки). */
export function specBottomPx(
  spec: ParagraphSpec,
  lines: readonly PlacedLine[] | undefined,
): number {
  const last = lines?.[lines.length - 1];
  return last ? last.bottomPx : spec.topPx + spec.lineHeightPx;
}

function breakDom(b: BreakSpec): HTMLElement {
  const wrap = document.createElement("span");
  wrap.className = "pl-break";
  if (b.br) wrap.appendChild(document.createElement("br"));
  const rise = document.createElement("span");
  rise.className = "pl-rise";
  rise.style.width = px(b.offsetPx);
  rise.style.height = px(Math.max(0, b.risePx));
  wrap.appendChild(rise);
  if (b.emptyFont) {
    // Пустая строка: высоту строки задаёт её шрифт из раскладки (LineBox.emptyFont).
    const strut = document.createElement("span");
    strut.className = "pl-empty-strut";
    strut.style.cssText = fontCss(b.emptyFont);
    strut.textContent = "​";
    wrap.appendChild(strut);
  }
  return wrap;
}

function hyphenDom(): HTMLElement {
  const s = document.createElement("span");
  s.className = "pl-hyphen";
  s.textContent = "-";
  return s;
}

function breakKey(b: BreakSpec): string {
  const f = b.emptyFont ? fontCss(b.emptyFont) : "";
  return `b|${b.br ? "1" : "0"}|${px(b.offsetPx)}|${px(b.risePx)}|${f}`;
}

/**
 * Спецификация декорации узла абзаца: по ней временно ставится следующий новый абзац, а по
 * `node` и `shape` видно, что абзац при новой раскладке только сдвинулся по вертикали.
 */
export interface ParaDecoSpec {
  kind: "para";
  bottomPx: number;
  /** Узел абзаца, для которого построены декорации. */
  node: PmNode | null;
  /** Ключ строк абзаца без положения на ленте (переносы, распорки, интервалы). */
  shape: string;
}

/** Ключ строк абзаца относительно его начала: всё, кроме верха абзаца на ленте. */
export function shapeKey(spec: ParagraphSpec): string {
  const parts = [px(spec.lineHeightPx), fontCss(spec.font)];
  for (const b of spec.breaks) parts.push(`${String(b.pos - spec.pos)}${breakKey(b)}`);
  for (const h of spec.hyphens) parts.push(`h${String(h.pos - spec.pos)}`);
  for (const w of spec.spacing) {
    parts.push(`w${String(w.from - spec.pos)}-${String(w.to - spec.pos)}:${px(w.wordSpacingPx)}`);
  }
  return parts.join(";");
}

function isParaSpec(spec: unknown): spec is ParaDecoSpec {
  return typeof spec === "object" && spec !== null && (spec as { kind?: unknown }).kind === "para";
}

/** Декорация узла абзаца: положение на ленте, высота строки, шрифт. */
function paraDecoration(
  spec: ParagraphSpec,
  bottomPx: number,
  node: PmNode | null,
  shape: string,
): Decoration {
  const nodeSpec: ParaDecoSpec = { kind: "para", bottomPx, node, shape };
  return Decoration.node(
    spec.pos,
    spec.end,
    { style: `top:${px(spec.topPx)};line-height:${px(spec.lineHeightPx)};${fontCss(spec.font)}` },
    nodeSpec,
  );
}

/** Декорации ProseMirror по данным абзаца. */
export function specDecorations(
  spec: ParagraphSpec,
  bottomPx: number,
  node: PmNode | null = null,
): Decoration[] {
  const out: Decoration[] = [paraDecoration(spec, bottomPx, node, shapeKey(spec))];
  for (const b of spec.breaks) {
    out.push(
      Decoration.widget(b.pos, () => breakDom(b), {
        side: -1,
        key: breakKey(b),
        ignoreSelection: true,
      }),
    );
  }
  for (const h of spec.hyphens) {
    out.push(
      Decoration.widget(h.pos, hyphenDom, {
        side: -2,
        key: "hyphen",
        marks: h.marks,
        ignoreSelection: true,
      }),
    );
  }
  for (const s of spec.spacing) {
    out.push(Decoration.inline(s.from, s.to, { style: `word-spacing:${px(s.wordSpacingPx)}` }));
  }
  return out;
}

/** Декорации, принадлежащие абзацу [from, to) (без соседних абзацев). */
function ownDecorations(set: DecorationSet, from: number, to: number): Decoration[] {
  return set.find(from, to).filter((d) => d.from >= from && d.to <= to);
}

/** Декорация узла абзаца [from, to) (null — декораций нет). */
function paraNodeDecoration(set: DecorationSet, from: number, to: number): Decoration | null {
  return set.find(from, to, isParaSpec).find((d) => d.from === from && d.to === to) ?? null;
}

/** Низ абзаца по его декорации узла (null — декораций нет). */
function decoratedBottom(set: DecorationSet, from: number, to: number): number | null {
  const spec: unknown = paraNodeDecoration(set, from, to)?.spec;
  return isParaSpec(spec) ? spec.bottomPx : null;
}

/** Данные абзаца с раскладкой ядра или временные (`own` нет) и его нижний край. */
function paragraphLayout(
  offset: number,
  node: PmNode,
  own: readonly PlacedLine[] | undefined,
  prevBottomPx: number,
): { spec: ParagraphSpec; bottom: number } {
  const a = paragraphAttrs(node);
  const spec = paragraphSpec(offset, node, own, prevBottomPx + emuToPx(a.spaceBeforeEmu));
  return { spec, bottom: specBottomPx(spec, own) + (own ? 0 : emuToPx(a.spaceAfterEmu)) };
}

/** Все декорации документа по раскладке (открытие документа). */
export function buildDecorations(
  doc: PmNode,
  lines: ReadonlyMap<string, readonly PlacedLine[]>,
): DecorationSet {
  const decos: Decoration[] = [];
  let bottom = 0;
  doc.forEach((node, offset) => {
    const own = lines.get(paragraphAttrs(node).id);
    const p = paragraphLayout(offset, node, own, bottom);
    decos.push(...specDecorations(p.spec, p.bottom, node));
    bottom = p.bottom;
  });
  return DecorationSet.create(doc, decos);
}

/**
 * Обновление по ответу ядра: перестраиваются только абзацы из `changed` (их строки есть на
 * изменённых страницах) и только «свежие» — текст которых не менялся после отправки в ядро
 * (`fresh`). Устаревшие сохраняют прежние декорации (уже перенесённые через правки), их
 * обновит следующий ответ. Остальные декорации не трогаются: ProseMirror не перерисовывает
 * неизменённые абзацы.
 */
export function updateDecorations(
  doc: PmNode,
  lines: ReadonlyMap<string, readonly PlacedLine[]>,
  changed: ReadonlySet<string>,
  fresh: (id: string, node: PmNode) => boolean,
  previous: DecorationSet,
  skipped?: Set<string>,
): DecorationSet {
  const remove: Decoration[] = [];
  const add: Decoration[] = [];
  let bottom = 0;
  doc.forEach((node, offset) => {
    const id = paragraphAttrs(node).id;
    const end = offset + node.nodeSize;
    if (changed.has(id) && fresh(id, node)) {
      const p = paragraphLayout(offset, node, lines.get(id), bottom);
      bottom = p.bottom;
      const shape = shapeKey(p.spec);
      const old = paraNodeDecoration(previous, offset, end);
      const oldSpec: unknown = old?.spec;
      if (old && isParaSpec(oldSpec) && oldSpec.node === node && oldSpec.shape === shape) {
        // Абзац не менялся и только сдвинулся (строка добавилась выше): виджеты и
        // интервалы прежние, меняется только декорация узла (верх на ленте).
        remove.push(old);
        add.push(paraDecoration(p.spec, p.bottom, node, shape));
        return;
      }
      remove.push(...ownDecorations(previous, offset, end));
      add.push(...specDecorations(p.spec, p.bottom, node));
      return;
    }
    if (changed.has(id)) skipped?.add(id);
    const own = lines.get(id);
    const last = own?.[own.length - 1];
    bottom = last ? last.bottomPx : (decoratedBottom(previous, offset, end) ?? bottom);
  });
  if (remove.length === 0 && add.length === 0) return previous;
  return previous.remove(remove).add(doc, add);
}

/**
 * Применение ответов ядра к декорациям с памятью об устаревших абзацах. Абзац, пропущенный
 * как устаревший, остаётся в `pending` и перерисовывается в следующем ответе, даже если его
 * страница в этом ответе не изменилась (правка не сдвинула переносы). Иначе он навсегда
 * остался бы с прежними переносами.
 */
export class DecorationUpdater {
  readonly pending = new Set<string>();

  apply(
    doc: PmNode,
    lines: ReadonlyMap<string, readonly PlacedLine[]>,
    changedPages: readonly { lines: readonly { paragraphId: string }[] }[],
    fresh: (id: string, node: PmNode) => boolean,
    previous: DecorationSet,
  ): DecorationSet {
    const changed = new Set(this.pending);
    for (const page of changedPages) {
      for (const line of page.lines) changed.add(line.paragraphId);
    }
    this.pending.clear();
    return updateDecorations(doc, lines, changed, fresh, previous, this.pending);
  }
}

/**
 * Временные декорации абзацам без декорации узла в диапазонах `ranges` (новый абзац после
 * Enter или вставки, пока ядро не ответило): абзац встаёт под предыдущим, а не в начало
 * документа.
 */
export function addProvisional(
  doc: PmNode,
  set: DecorationSet,
  ranges: readonly (readonly [number, number])[],
  lines?: ReadonlyMap<string, readonly PlacedLine[]>,
): DecorationSet {
  const add: Decoration[] = [];
  /** Низ уже добавленных временных абзацев по позиции. */
  const added = new Map<number, number>();
  for (const [from, to] of ranges) {
    const a = Math.max(0, Math.min(from, doc.content.size));
    const b = Math.max(a, Math.min(to, doc.content.size));
    doc.nodesBetween(a, b, (node, pos) => {
      if (node.type.name !== "paragraph") return true;
      if (added.has(pos)) return false;
      const end = pos + node.nodeSize;
      if (decoratedBottom(set, pos, end) !== null) return false;
      let prevBottom = 0;
      const prev = doc.resolve(pos).nodeBefore;
      if (prev) {
        const prevPos = pos - prev.nodeSize;
        prevBottom = added.get(prevPos) ?? decoratedBottom(set, prevPos, pos) ?? 0;
      }
      // Абзац, разделённый Enter, остаётся на своём месте: верх — по его прежним строкам.
      const a = paragraphAttrs(node);
      const known = lines?.get(a.id)?.[0];
      const top = known ? known.topPx : prevBottom + emuToPx(a.spaceBeforeEmu);
      const spec = paragraphSpec(pos, node, undefined, top);
      const bottom = specBottomPx(spec, undefined) + emuToPx(a.spaceAfterEmu);
      added.set(pos, bottom);
      add.push(...specDecorations(spec, bottom, node));
      return false;
    });
  }
  return add.length > 0 ? set.add(doc, add) : set;
}
