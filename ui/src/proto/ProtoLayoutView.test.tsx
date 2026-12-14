import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

vi.mock("../core/api", () => ({
  protoLayoutOpen: () => Promise.reject(new Error("в тестах передаётся load")),
  protoLayoutClose: () => Promise.resolve(),
}));

import type { ProtoDocument, ProtoLayoutDocument } from "../core/types";
import { DEFAULT_PARAMS } from "./params";
import { ProtoLayoutView } from "./ProtoLayoutView";
import { fixtureDocument } from "./test/fixture";

function lineTexts(container: HTMLElement): string[] {
  return Array.from(container.querySelectorAll("[data-line-text]")).map((e) => e.textContent);
}

function pageTransforms(container: HTMLElement): string[] {
  return Array.from(container.querySelectorAll<HTMLElement>("[data-page-index]")).map(
    (e) => e.style.transform,
  );
}

describe("ProtoLayoutView", () => {
  it("рисует страницы и строки из LayoutResult", async () => {
    const load = vi.fn<(d: ProtoDocument) => Promise<ProtoLayoutDocument>>(() =>
      Promise.resolve(fixtureDocument()),
    );
    const { container } = render(<ProtoLayoutView initial={DEFAULT_PARAMS} load={load} />);
    expect(await screen.findByLabelText("Страница 2")).toBeInTheDocument();
    expect(load).toHaveBeenCalledWith("contract100");
    expect(lineTexts(container)).toEqual([
      "Цена 3\u00A0500\u00A0000 руб. пред\u00AD-",
      "усмотрено жирным",
      "",
    ]);
    const line = container.querySelector<HTMLElement>('[data-line-key="0:0"]');
    expect(line?.style.wordSpacing).toBe("2px");
    expect(parseFloat(line?.style.left ?? "")).toBeCloseTo(1_530_000 / 9525, 2);
    // U+00A0 не растягивается (word-spacing: 0), как в ядре и Word.
    const nbsp = Array.from(line?.querySelectorAll<HTMLElement>("span span") ?? []).find(
      (s) => s.textContent === "\u00A0",
    );
    expect(nbsp?.style.wordSpacing).toBe("0px");
  });

  it("у пустой строки шрифт блока (strut) задан из ядра, а не шрифт интерфейса", async () => {
    const load = () => Promise.resolve(fixtureDocument());
    const { container } = render(<ProtoLayoutView initial={DEFAULT_PARAMS} load={load} />);
    await screen.findByLabelText("Страница 2");
    const empty = container.querySelector<HTMLElement>('[data-line-key="1:0"]');
    expect(empty?.style.fontFamily).toContain("RDK Liberation Sans");
    expect(parseFloat(empty?.style.fontSize ?? "")).toBeCloseTo(16, 3); // 12 пт
    expect(empty?.style.fontStyle).toBe("italic");
    expect(empty?.style.fontWeight).toBe("400");
    const first = container.querySelector<HTMLElement>('[data-line-key="0:0"]');
    expect(first?.style.fontFamily).toContain("RDK PT Astra Serif");
  });

  it("K6: масштаб меняет только transform страницы, строки те же", async () => {
    const load = () => Promise.resolve(fixtureDocument());
    const { container } = render(<ProtoLayoutView initial={DEFAULT_PARAMS} load={load} />);
    await screen.findByLabelText("Страница 1");
    const before = lineTexts(container);
    const positions = () =>
      Array.from(container.querySelectorAll<HTMLElement>("[data-line-key]")).map(
        (e) => `${e.style.left}|${e.style.top}|${e.style.wordSpacing}`,
      );
    const posBefore = positions();
    expect(pageTransforms(container)).toEqual(["scale(1)", "scale(1)"]);

    for (const z of ["0.5", "2"]) {
      fireEvent.change(screen.getByLabelText("Масштаб"), { target: { value: z } });
      expect(pageTransforms(container)).toEqual([`scale(${z})`, `scale(${z})`]);
      expect(lineTexts(container)).toEqual(before);
      expect(positions()).toEqual(posBefore);
    }
  });

  it("ошибка ядра показывается сообщением", async () => {
    // Ядро (invoke) отклоняет обещание объектом CoreError, а не Error (ADR-0003 п. 4).
    const load = () =>
      // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors
      Promise.reject<ProtoLayoutDocument>({ code: "font", message: "Ошибка шрифта" });
    render(<ProtoLayoutView initial={DEFAULT_PARAMS} load={load} />);
    expect(await screen.findByRole("alert")).toHaveTextContent("Ошибка шрифта");
  });
});
