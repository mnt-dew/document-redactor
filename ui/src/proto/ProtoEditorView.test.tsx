import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

vi.mock("../core/api", () => ({
  protoLayoutOpen: () => Promise.reject(new Error("в тестах передаётся api")),
  protoLayoutUpdate: () => Promise.reject(new Error("в тестах передаётся api")),
  protoLayoutClose: () => Promise.resolve(),
  protoExportPdf: () => Promise.reject(new Error("в тестах передаётся api")),
}));

import type {
  LayoutDelta,
  LayoutPatch,
  ProtoDocument,
  ProtoLayoutDocument,
  ProtoPdfExport,
} from "../core/types";
import { type EditorApi, ProtoEditorView } from "./ProtoEditorView";
import { DEFAULT_PARAMS } from "./params";
import { fixtureDocument } from "./test/fixture";

function api(): EditorApi & { closed: string[] } {
  const closed: string[] = [];
  return {
    closed,
    open: vi.fn<(d: ProtoDocument) => Promise<ProtoLayoutDocument>>(() =>
      Promise.resolve(fixtureDocument()),
    ),
    update: vi.fn<(p: LayoutPatch) => Promise<LayoutDelta>>(() => new Promise(() => undefined)),
    close: (id: string) => {
      closed.push(id);
      return Promise.resolve();
    },
    exportPdf: vi.fn<(id: string) => Promise<ProtoPdfExport>>((id: string) =>
      Promise.resolve({ path: `C:\\data\\proto-pdf\\${id}.pdf`, pageCount: 2, sizeBytes: 1000 }),
    ),
  };
}

describe("ProtoEditorView", () => {
  it("открывает документ: страницы, абзацы и декорации раскладки", async () => {
    const a = api();
    const { container, unmount } = render(<ProtoEditorView initial={DEFAULT_PARAMS} api={a} />);
    await waitFor(() => {
      expect(container.querySelectorAll(".pl-page")).toHaveLength(2);
    });
    const editor = container.querySelector(".pl-editor");
    expect(editor?.getAttribute("contenteditable")).toBe("true");
    const paras = container.querySelectorAll<HTMLElement>("p.pl-para");
    expect(paras).toHaveLength(2);
    // Положение абзаца и шрифт — из декорации узла (CSSOM).
    expect(parseFloat(paras[0]?.style.top ?? "")).toBeCloseTo(720_000 / 9525, 2);
    expect(paras[0]?.style.fontFamily).toContain("RDK PT Astra Serif");
    // Разрывы строк: 2 у первого абзаца, 1 у пустого; один <br> (вторая строка).
    expect(container.querySelectorAll(".pl-break")).toHaveLength(3);
    expect(container.querySelectorAll(".pl-break br")).toHaveLength(1);
    expect(container.querySelectorAll(".pl-hyphen")).toHaveLength(1);
    expect(screen.getByTestId("latency-stats").textContent).toContain("замеров нет");
    unmount();
  });

  it("закрывает сеанс ядра при размонтировании", async () => {
    const a = api();
    const { container, unmount } = render(<ProtoEditorView initial={DEFAULT_PARAMS} api={a} />);
    await waitFor(() => {
      expect(container.querySelector(".pl-editor")).not.toBeNull();
    });
    expect(a.closed).toEqual([]);
    unmount();
    expect(a.closed).toEqual(["layout-1"]);
  });

  it("закрывает сеанс, если ответ на открытие пришёл после размонтирования", async () => {
    const a = api();
    let resolve: (d: ProtoLayoutDocument) => void = () => undefined;
    a.open = () =>
      new Promise((r) => {
        resolve = r;
      });
    const { unmount } = render(<ProtoEditorView initial={DEFAULT_PARAMS} api={a} />);
    unmount();
    resolve(fixtureDocument());
    await waitFor(() => {
      expect(a.closed).toEqual(["layout-1"]);
    });
  });
});

describe("ProtoEditorView: экспорт в PDF", () => {
  it("кнопка вызывает экспорт сеанса и показывает путь к файлу", async () => {
    const a = api();
    const { unmount } = render(<ProtoEditorView initial={DEFAULT_PARAMS} api={a} />);
    const button = await screen.findByRole("button", { name: "Экспорт в PDF" });
    await waitFor(() => {
      expect(button).not.toBeDisabled();
    });
    fireEvent.click(button);
    await waitFor(() => {
      expect(screen.getByRole("status").textContent).toContain("layout-1.pdf");
    });
    expect(a.exportPdf).toHaveBeenCalledWith("layout-1");
    expect(screen.getByRole("status").textContent).toContain("страниц: 2");
    unmount();
  });

  it("ошибка ядра показывается без подробностей", async () => {
    const a = api();
    // Ошибка команды ядра — объект { code, message } (CoreError).
    a.exportPdf = () =>
      Promise.reject(
        Object.assign(new Error("ядро"), { code: "io", message: "Не удалось записать файл PDF" }),
      );
    const { unmount } = render(<ProtoEditorView initial={DEFAULT_PARAMS} api={a} />);
    const button = await screen.findByRole("button", { name: "Экспорт в PDF" });
    await waitFor(() => {
      expect(button).not.toBeDisabled();
    });
    fireEvent.click(button);
    await waitFor(() => {
      expect(screen.getByRole("status").textContent).toBe(
        "PDF не сохранён: Не удалось записать файл PDF",
      );
    });
    unmount();
  });
});
