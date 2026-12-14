// Плагины ProseMirror прототипа редактора (S0-23): декорации раскладки, уникальные id
// абзацев, клавиши, история правок.
import { baseKeymap, chainCommands, splitBlockAs, toggleMark } from "prosemirror-commands";
import { history, redo, undo } from "prosemirror-history";
import { keymap } from "prosemirror-keymap";
import type { Node as PmNode } from "prosemirror-model";
import { type Command, EditorState, Plugin, PluginKey, type Transaction } from "prosemirror-state";
import { DecorationSet } from "prosemirror-view";
import { caretKeys } from "./caret";
import { addProvisional } from "./decorations";
import { uuidV4 } from "./docModel";
import type { PlacedLine } from "./layoutStore";
import { paragraphAttrs, schema } from "./schema";

/** Декорации раскладки: заменяются целиком метой, иначе переносятся через изменения. */
export const layoutKey = new PluginKey<DecorationSet>("rdk-layout");

export function layoutPlugin(
  initial: DecorationSet,
  lines?: () => ReadonlyMap<string, readonly PlacedLine[]>,
): Plugin<DecorationSet> {
  return new Plugin<DecorationSet>({
    key: layoutKey,
    state: {
      init: () => initial,
      apply(tr, set) {
        const next = tr.getMeta(layoutKey) as DecorationSet | undefined;
        if (next) return next;
        const mapped = set.map(tr.mapping, tr.doc);
        return tr.docChanged
          ? addProvisional(tr.doc, mapped, changedRanges(tr), lines?.())
          : mapped;
      },
    },
    props: {
      decorations: (state) => layoutKey.getState(state) ?? null,
    },
  });
}

/** Изменённые диапазоны транзакции в координатах итогового документа. */
export function changedRanges(tr: Transaction): [number, number][] {
  const ranges: [number, number][] = [];
  tr.mapping.maps.forEach((map, i) => {
    const rest = tr.mapping.slice(i + 1);
    map.forEach((_oldStart, _oldEnd, newStart, newEnd) => {
      ranges.push([rest.map(newStart, -1), rest.map(newEnd, 1)]);
    });
  });
  return ranges;
}

/** Транзакция только с новыми декорациями (не меняет документ и историю). */
export function setLayoutDecorations(state: EditorState, set: DecorationSet): Transaction {
  return state.tr.setMeta(layoutKey, set).setMeta("addToHistory", false);
}

/**
 * Пустые и повторяющиеся id абзацев (вставка из буфера, деление абзаца стандартными
 * командами) заменяются новыми UUID: id — ключ абзаца в ядре (MODEL-2 на этапе 1).
 */
export function fixParagraphIds(
  doc: PmNode,
  tr: Transaction,
  newId: () => string = uuidV4,
): boolean {
  const seen = new Set<string>();
  let changed = false;
  doc.forEach((node, offset) => {
    const id = paragraphAttrs(node).id;
    if (id && !seen.has(id)) {
      seen.add(id);
      return;
    }
    let fresh = newId();
    while (seen.has(fresh)) fresh = newId();
    seen.add(fresh);
    tr.setNodeAttribute(offset, "id", fresh);
    changed = true;
  });
  return changed;
}

export const uniqueIdsPlugin = new Plugin({
  appendTransaction(trs, _old, state) {
    if (!trs.some((t) => t.docChanged)) return null;
    const tr = state.tr;
    return fixParagraphIds(state.doc, tr) ? tr : null;
  },
});

/** Enter: новый абзац с теми же свойствами и новым id (как в Word). */
export const splitParagraph: Command = splitBlockAs((node) => ({
  type: node.type,
  attrs: { ...node.attrs, id: uuidV4() },
}));

/** Shift+Enter: принудительный разрыв строки «\n» внутри абзаца. */
export const lineBreak: Command = (state, dispatch) => {
  if (dispatch) dispatch(state.tr.insertText("\n").scrollIntoView());
  return true;
};

export function editorPlugins(
  initial: DecorationSet,
  lines?: () => ReadonlyMap<string, readonly PlacedLine[]>,
): Plugin[] {
  const noLines = new Map<string, readonly PlacedLine[]>();
  return [
    layoutPlugin(initial, lines),
    uniqueIdsPlugin,
    history(),
    keymap(caretKeys(lines ?? (() => noLines))),
    keymap({
      "Mod-z": undo,
      "Mod-y": redo,
      "Shift-Mod-z": redo,
      "Mod-b": toggleMark(schema.marks.bold),
      "Mod-i": toggleMark(schema.marks.italic),
      "Shift-Enter": lineBreak,
    }),
    keymap({
      ...baseKeymap,
      Enter: chainCommands(splitParagraph, baseKeymap["Enter"] ?? (() => false)),
    }),
  ];
}

export function createEditorState(
  doc: PmNode,
  initial: DecorationSet,
  lines?: () => ReadonlyMap<string, readonly PlacedLine[]>,
): EditorState {
  return EditorState.create({ doc, plugins: editorPlugins(initial, lines) });
}
