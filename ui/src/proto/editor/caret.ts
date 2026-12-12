// Курсор в постраничном виде (S0-23; ADR-0001, вариант C1): перемещение стрелками по пустым
// строкам. Строка после принудительного разрыва «\n»
// начинается с виджета-разрыва (contenteditable=false, inline-block). Chromium (WebView2) на
// такой границе путает строки: позицию «после \n, перед виджетом» он относит к предыдущей
// строке, поэтому ↑/↓ по серии пустых строк (Shift+Enter несколько раз) перескакивает через
// одну, а ← через «\n» — сразу на два символа (дефект K5, п. 13). Где участвует пустая строка
// или «\n», курсор двигает редактор сам — по строкам из раскладки ядра; в остальных случаях
// работает браузер (столбец, кластеры, суррогатные пары).
import type { Node as PmNode } from "prosemirror-model";
import { type Command, TextSelection } from "prosemirror-state";
import type { EditorView } from "prosemirror-view";
import { FORCED_BREAKS } from "./decorations";
import type { PlacedLine } from "./layoutStore";
import { paragraphAttrs } from "./schema";

type LinesMap = ReadonlyMap<string, readonly PlacedLine[]>;

/** Строки абзаца, если раскладка соответствует его текущему тексту (иначе null). */
function currentLines(node: PmNode, lines: LinesMap): readonly PlacedLine[] | null {
  const own = lines.get(paragraphAttrs(node).id);
  const last = own?.[own.length - 1];
  // Ответ ядра ещё не пришёл после правки: строки не совпадают с текстом.
  if (!own || last?.box.end !== node.content.size) return null;
  return own;
}

function isEmptyLine(l: PlacedLine): boolean {
  return l.box.bodyEnd === l.box.start;
}

/** Строка раскладки и позиция начала текста её абзаца в документе. */
export interface LineAt {
  line: PlacedLine;
  /** Позиция начала содержимого абзаца (pos абзаца + 1). */
  base: number;
}

/**
 * Текущая строка курсора и строка над ней (`dir` = -1) или под ней (1), в том числе в
 * соседнем абзаце. Курсор на границе строк относится к следующей строке (виджет-разрыв стоит
 * перед позицией). null — раскладка не соответствует тексту или строки дальше нет.
 */
export function verticalTarget(
  doc: PmNode,
  lines: LinesMap,
  head: number,
  dir: -1 | 1,
): { current: LineAt; target: LineAt } | null {
  const $head = doc.resolve(head);
  if ($head.depth !== 1) return null;
  const para = $head.parent;
  const paraPos = $head.before(1);
  const own = currentLines(para, lines);
  if (!own) return null;
  const off = $head.parentOffset;
  let idx = 0;
  own.forEach((l, i) => {
    if (l.box.start <= off) idx = i;
  });
  const cur = own[idx];
  if (!cur) return null;
  const current = { line: cur, base: paraPos + 1 };
  const inPara = own[idx + dir];
  if (inPara) return { current, target: { line: inPara, base: paraPos + 1 } };
  // Соседний абзац.
  const index = $head.index(0);
  const nextIndex = index + dir;
  if (nextIndex < 0 || nextIndex >= doc.childCount) return null;
  let pos = 0;
  for (let i = 0; i < nextIndex; i++) pos += doc.child(i).nodeSize;
  const neighbour = currentLines(doc.child(nextIndex), lines);
  const line = dir < 0 ? neighbour?.[neighbour.length - 1] : neighbour?.[0];
  if (!line) return null;
  return { current, target: { line, base: pos + 1 } };
}

/** Координаты для перемещения по вертикали (в тестах подменяются: в jsdom раскладки нет). */
export interface CaretGeometry {
  /** X позиции от левого края редактора, CSS px. */
  xAt(view: EditorView, pos: number): number | null;
  /** Позиция в строке ближе всего к X (от левого края редактора). */
  posAt(view: EditorView, x: number, line: PlacedLine): number | null;
}

export const domGeometry: CaretGeometry = {
  xAt(view, pos) {
    try {
      return view.coordsAtPos(pos, 1).left - view.dom.getBoundingClientRect().left;
    } catch {
      return null;
    }
  },
  posAt(view, x, line) {
    const r = view.dom.getBoundingClientRect();
    const hit = view.posAtCoords({
      left: r.left + x,
      top: r.top + (line.topPx + line.bottomPx) / 2,
    });
    return hit ? hit.pos : null;
  },
};

/**
 * ↑/↓ (с Shift — расширение выделения), если текущая или целевая строка пустая. Столбец
 * сохраняется при проходе через пустые строки.
 */
export function verticalMotion(
  lines: () => LinesMap,
  geometry: CaretGeometry = domGeometry,
): (dir: -1 | 1, extend: boolean) => Command {
  /** Столбец последнего перемещения: действует, пока курсор там, куда его поставили. */
  let goal: { pos: number; x: number } | null = null;
  return (dir, extend) => (state, dispatch, view) => {
    const sel = state.selection;
    if (!(sel instanceof TextSelection) || !view) return false;
    if (!extend && !sel.empty) return false;
    const found = verticalTarget(state.doc, lines(), sel.head, dir);
    if (!found) return false;
    const { current, target } = found;
    if (!isEmptyLine(current.line) && !isEmptyLine(target.line)) return false;
    let x = goal?.pos === sel.head ? goal.x : null;
    x ??= isEmptyLine(current.line) ? current.line.offsetPx : geometry.xAt(view, sel.head);
    x ??= current.line.offsetPx;
    const from = target.base + target.line.box.start;
    const to = target.base + target.line.box.bodyEnd;
    let pos = from;
    if (!isEmptyLine(target.line)) {
      const hit = geometry.posAt(view, x, target.line);
      pos = hit === null ? from : Math.min(to, Math.max(from, hit));
    }
    goal = { pos, x };
    if (dispatch) {
      const next = extend
        ? TextSelection.create(state.doc, sel.anchor, pos)
        : TextSelection.create(state.doc, pos);
      dispatch(state.tr.setSelection(next).scrollIntoView());
    }
    return true;
  };
}

/** ←/→ через принудительный разрыв «\n» — ровно на один символ. */
export function crossForcedBreak(dir: -1 | 1, extend: boolean): Command {
  return (state, dispatch) => {
    const sel = state.selection;
    if (!(sel instanceof TextSelection)) return false;
    if (!extend && !sel.empty) return false;
    const $head = sel.$head;
    const near = dir < 0 ? $head.nodeBefore : $head.nodeAfter;
    const text = near?.isText ? (near.text ?? "") : "";
    const ch = dir < 0 ? text.slice(-1) : text.slice(0, 1);
    if (!FORCED_BREAKS.has(ch)) return false;
    const pos = sel.head + dir;
    if (dispatch) {
      const next = extend
        ? TextSelection.create(state.doc, sel.anchor, pos)
        : TextSelection.create(state.doc, pos);
      dispatch(state.tr.setSelection(next).scrollIntoView());
    }
    return true;
  };
}

/** Клавиши перемещения курсора по строкам раскладки. */
export function caretKeys(
  lines: () => LinesMap,
  geometry: CaretGeometry = domGeometry,
): Record<string, Command> {
  const vertical = verticalMotion(lines, geometry);
  return {
    ArrowUp: vertical(-1, false),
    ArrowDown: vertical(1, false),
    "Shift-ArrowUp": vertical(-1, true),
    "Shift-ArrowDown": vertical(1, true),
    ArrowLeft: crossForcedBreak(-1, false),
    ArrowRight: crossForcedBreak(1, false),
    "Shift-ArrowLeft": crossForcedBreak(-1, true),
    "Shift-ArrowRight": crossForcedBreak(1, true),
  };
}
