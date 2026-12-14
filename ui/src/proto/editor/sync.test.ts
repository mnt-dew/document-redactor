import { describe, expect, it, vi } from "vitest";
import { DecorationSet } from "prosemirror-view";
import type { EditorState } from "prosemirror-state";
import type { LayoutDelta, LayoutPatch } from "../../core/types";
import { fixtureDocument, PARA_1, PARA_2 } from "../test/fixture";
import { docFromLayout } from "./docModel";
import { createEditorState } from "./plugins";
import { LayoutSync, type SyncResult } from "./sync";

function delta(): LayoutDelta {
  return {
    changedPages: [],
    pageCount: 2,
    shapedParagraphs: 1,
    timings: { shapingUs: 1, breakingUs: 1, totalUs: 2 },
  };
}

/** Управляемый «ядро»: ответы отдаются вручную. */
function fakeCore() {
  const calls: {
    patch: LayoutPatch;
    resolve: (d: LayoutDelta) => void;
    reject: (e: unknown) => void;
  }[] = [];
  const update = vi.fn(
    (patch: LayoutPatch) =>
      new Promise<LayoutDelta>((resolve, reject) => {
        calls.push({ patch, resolve, reject });
      }),
  );
  return { calls, update };
}

function typeAt(s: EditorState, paraIndex: number, text: string): EditorState {
  let pos = 0;
  s.doc.forEach((_n, o, i) => {
    if (i === paraIndex) pos = o + 1;
  });
  return s.apply(s.tr.insertText(text, pos));
}

async function settle() {
  await Promise.resolve();
  await Promise.resolve();
}

function setup() {
  const core = fakeCore();
  const results: SyncResult[] = [];
  const errors: unknown[] = [];
  let s = createEditorState(docFromLayout(fixtureDocument()), DecorationSet.empty);
  const sync = new LayoutSync({
    sessionId: "layout-1",
    initialDoc: s.doc,
    update: core.update,
    onResult: (r) => results.push(r),
    onError: (e) => errors.push(e),
    now: () => 0,
  });
  const type = (para: number, text: string, time: number) => {
    s = typeAt(s, para, text);
    sync.docChanged(s.doc, time);
  };
  return { core, results, errors, sync, type, doc: () => s.doc };
}

describe("LayoutSync", () => {
  it("первое нажатие уходит сразу, следующие объединяются в один запрос", async () => {
    const { core, results, type } = setup();
    type(0, "а", 1);
    expect(core.calls).toHaveLength(1);
    type(0, "б", 2);
    type(1, "в", 3);
    // Пока ядро считает, новых запросов нет.
    expect(core.calls).toHaveLength(1);
    core.calls[0]?.resolve(delta());
    await settle();
    // Первый ответ устарел: нажатия перенесены в следующий запрос, их задержка — по нему.
    expect(results[0]?.stale).toBe(true);
    expect(results[0]?.inputs).toEqual([]);
    expect(core.calls).toHaveLength(2);
    const second = core.calls[1]?.patch;
    expect(second?.upsert.map((p) => p.id).sort()).toEqual([PARA_1, PARA_2].sort());
    expect(second?.order).toBeNull();
    core.calls[1]?.resolve(delta());
    await settle();
    expect(results[1]?.stale).toBe(false);
    expect(results[1]?.inputs).toEqual([1, 2, 3]);
    expect(core.calls).toHaveLength(2);
  });

  it("ответ относится к отправленному документу (sentDoc)", async () => {
    const { core, results, type, doc } = setup();
    type(0, "а", 1);
    const sent = doc();
    type(0, "б", 2);
    core.calls[0]?.resolve(delta());
    await settle();
    expect(results[0]?.sentDoc).toBe(sent);
    expect(results[0]?.sentDoc).not.toBe(doc());
  });

  it("после close ответы отбрасываются и запросов нет", async () => {
    const { core, results, sync, type } = setup();
    type(0, "а", 1);
    sync.close();
    core.calls[0]?.resolve(delta());
    await settle();
    expect(results).toEqual([]);
    type(0, "б", 2);
    expect(core.calls).toHaveLength(1);
  });

  it("ошибка ядра останавливает отправку", async () => {
    const { core, errors, type } = setup();
    type(0, "а", 1);
    core.calls[0]?.reject({ code: "not_found", message: "Сеанс раскладки не найден" });
    await settle();
    expect(errors).toHaveLength(1);
    type(0, "б", 2);
    expect(core.calls).toHaveLength(1);
  });

  it("документ вернулся к посчитанному — запроса нет", () => {
    const core = fakeCore();
    const s = createEditorState(docFromLayout(fixtureDocument()), DecorationSet.empty);
    const sync = new LayoutSync({
      sessionId: "x",
      initialDoc: s.doc,
      update: core.update,
      onResult: () => undefined,
      onError: () => undefined,
    });
    sync.docChanged(s.doc, 1);
    expect(core.calls).toHaveLength(0);
    expect(sync.requests).toBe(0);
  });

  it("исключение при применении ответа — ошибка и остановка, а не тихое расхождение", async () => {
    const core = fakeCore();
    const errors: unknown[] = [];
    let s = createEditorState(docFromLayout(fixtureDocument()), DecorationSet.empty);
    const sync = new LayoutSync({
      sessionId: "x",
      initialDoc: s.doc,
      update: core.update,
      onResult: () => {
        throw new Error("раскладка: страницы дельты идут не подряд");
      },
      onError: (e) => errors.push(e),
    });
    s = typeAt(s, 0, "а");
    sync.docChanged(s.doc, 1);
    s = typeAt(s, 0, "б");
    sync.docChanged(s.doc, 2);
    core.calls[0]?.resolve(delta());
    await settle();
    expect(errors).toHaveLength(1);
    // Отложенная правка не отправляется: состояние ядра и интерфейса разошлось.
    expect(core.calls).toHaveLength(1);
    s = typeAt(s, 0, "в");
    sync.docChanged(s.doc, 3);
    expect(core.calls).toHaveLength(1);
  });
});
