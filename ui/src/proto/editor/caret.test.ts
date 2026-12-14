import { describe, expect, it } from "vitest";
import type { Node as PmNode } from "prosemirror-model";
import { EditorState, TextSelection, type Command } from "prosemirror-state";
import type { EditorView } from "prosemirror-view";
import type { LineBox } from "../../core/types";
import { caretKeys, type CaretGeometry, crossForcedBreak, verticalTarget } from "./caret";
import type { PlacedLine } from "./layoutStore";
import { schema } from "./schema";

// Абзац «абв» + три Shift+Enter: строки [0,4) «абв\n», [4,5) «\n», [5,6) «\n», [6,6) пустая.
// Второй абзац «где ёж» в одну строку.
const P1 = "p1";
const P2 = "p2";

function line(paragraphId: string, start: number, end: number, bodyEnd: number, i: number) {
  const box = { paragraphId, start, end, bodyEnd } as LineBox;
  return { page: 0, box, topPx: i * 20, bottomPx: i * 20 + 20, offsetPx: 0 } as PlacedLine;
}

function setup(text1 = "абв\n\n\n") {
  const doc = schema.node("doc", null, [
    schema.node("paragraph", { id: P1 }, schema.text(text1)),
    schema.node("paragraph", { id: P2 }, schema.text("где ёж")),
  ]);
  const lines = new Map<string, PlacedLine[]>([
    [P1, [line(P1, 0, 4, 3, 0), line(P1, 4, 5, 4, 1), line(P1, 5, 6, 5, 2), line(P1, 6, 6, 6, 3)]],
    [P2, [line(P2, 0, 6, 6, 4)]],
  ]);
  return { doc, lines };
}

/** Позиция текста абзаца P1 (начало содержимого — 1). */
const p1 = (off: number) => 1 + off;
/** Позиция текста абзаца P2: после P1 (6 символов + 2 границы). */
const p2 = (off: number) => 9 + off;

/** Геометрия без браузера: X позиции и позиция по X задаются тестом. */
function fakeGeometry(xs: Record<number, number> = {}, hit: number | null = null) {
  const calls: { x: number; line: PlacedLine }[] = [];
  const geometry: CaretGeometry = {
    xAt: (_v, pos) => xs[pos] ?? null,
    posAt: (_v, x, l) => {
      calls.push({ x, line: l });
      return hit;
    },
  };
  return { geometry, calls };
}

/** Вид для команд: геометрия подменена, сам вид командам не нужен. */
const VIEW = Object.create(null) as EditorView;

function run(state: EditorState, cmd: Command | undefined): EditorState {
  if (!cmd) throw new Error("нет команды");
  let next = state;
  const handled = cmd(state, (tr) => (next = state.apply(tr)), VIEW);
  return handled ? next : state;
}

function at(doc: PmNode, pos: number, anchor = pos): EditorState {
  const state = EditorState.create({ doc });
  return state.apply(state.tr.setSelection(TextSelection.create(doc, anchor, pos)));
}

describe("verticalTarget", () => {
  it("курсор на границе строк относится к следующей строке", () => {
    const { doc, lines } = setup();
    const t = verticalTarget(doc, lines, p1(4), -1);
    expect(t?.current.line.box.start).toBe(4);
    expect(t?.target.line.box.start).toBe(0);
  });

  it("строка в соседнем абзаце", () => {
    const { doc, lines } = setup();
    expect(verticalTarget(doc, lines, p1(6), 1)?.target).toMatchObject({ base: 9 });
    expect(verticalTarget(doc, lines, p2(2), -1)?.target.line.box.start).toBe(6);
    expect(verticalTarget(doc, lines, p2(2), 1)).toBeNull();
  });

  it("раскладка не соответствует тексту (ответ ядра ещё не пришёл) — null", () => {
    const { doc, lines } = setup("абв\n\n\n\n");
    expect(verticalTarget(doc, lines, p1(7), -1)).toBeNull();
  });
});

describe("↑/↓ по пустым строкам (дефект K5, Shift+Enter)", () => {
  it("↑ с последней пустой строки — по одной строке, без пропусков", () => {
    const { doc, lines } = setup();
    const keys = caretKeys(() => lines, fakeGeometry().geometry);
    let state = at(doc, p1(6));
    const heads: number[] = [];
    for (let i = 0; i < 3; i++) {
      state = run(state, keys["ArrowUp"]);
      heads.push(state.selection.head);
    }
    // 6 → 5 → 4 → начало строки с текстом (X пустой строки — её левый край).
    expect(heads).toEqual([p1(5), p1(4), p1(0)]);
  });

  it("↓ с текста на пустые строки и дальше в следующий абзац; столбец сохраняется", () => {
    const { doc, lines } = setup();
    const { geometry, calls } = fakeGeometry({ [p1(2)]: 30 }, p2(3));
    const keys = caretKeys(() => lines, geometry);
    let state = at(doc, p1(2));
    const heads: number[] = [];
    for (let i = 0; i < 4; i++) {
      state = run(state, keys["ArrowDown"]);
      heads.push(state.selection.head);
    }
    expect(heads).toEqual([p1(4), p1(5), p1(6), p2(3)]);
    // В строку с текстом — по X исходной позиции, а не по краю пустых строк.
    expect(calls).toHaveLength(1);
    expect(calls[0]?.x).toBe(30);
  });

  it("позиция по X ограничена видимой частью целевой строки", () => {
    const { doc, lines } = setup();
    const keys = caretKeys(() => lines, fakeGeometry({}, p1(4)).geometry);
    // Из пустой строки вверх; «попадание» в \n в конце строки — курсор перед ним.
    const state = run(at(doc, p1(4)), keys["ArrowUp"]);
    expect(state.selection.head).toBe(p1(3));
  });

  it("Shift — расширяет выделение", () => {
    const { doc, lines } = setup();
    const keys = caretKeys(() => lines, fakeGeometry().geometry);
    const state = run(at(doc, p1(6)), keys["Shift-ArrowUp"]);
    expect([state.selection.anchor, state.selection.head]).toEqual([p1(6), p1(5)]);
  });

  it("между строками с текстом курсор двигает браузер", () => {
    const { doc, lines } = setup();
    const keys = caretKeys(() => lines, fakeGeometry().geometry);
    const cmd = keys["ArrowDown"];
    if (!cmd) throw new Error("нет команды");
    // Последний абзац, последняя строка: дальше строки нет.
    expect(cmd(at(doc, p2(2)), undefined, VIEW)).toBe(false);
    // Строки с текстом подряд (абзац без пустых строк).
    const { doc: d2, lines: l2 } = setup("абв");
    l2.set(P1, [line(P1, 0, 3, 3, 0)]);
    expect(cmd(at(d2, 2), undefined, VIEW)).toBe(false);
  });
});

describe("←/→ через «\\n»", () => {
  it("ровно на один символ", () => {
    const { doc } = setup();
    expect(run(at(doc, p1(4)), crossForcedBreak(-1, false)).selection.head).toBe(p1(3));
    expect(run(at(doc, p1(3)), crossForcedBreak(1, false)).selection.head).toBe(p1(4));
    expect(run(at(doc, p1(5)), crossForcedBreak(-1, false)).selection.head).toBe(p1(4));
    const ext = run(at(doc, p1(5)), crossForcedBreak(-1, true)).selection;
    expect([ext.anchor, ext.head]).toEqual([p1(5), p1(4)]);
  });

  it("обычные символы — браузеру", () => {
    const { doc } = setup();
    expect(crossForcedBreak(-1, false)(at(doc, p1(2)), undefined)).toBe(false);
    expect(crossForcedBreak(1, false)(at(doc, p1(2)), undefined)).toBe(false);
    // Выделение без Shift — браузер его схлопывает.
    expect(crossForcedBreak(-1, false)(at(doc, p1(4), p1(2)), undefined)).toBe(false);
  });
});
