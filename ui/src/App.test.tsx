import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

vi.mock("./core/api", () => ({
  appInfo: () => Promise.reject(new Error("нет ядра в тесте")),
  fontLicenses: () => Promise.reject(new Error("нет ядра в тесте")),
  protoLayoutOpen: () => Promise.reject(new Error("нет ядра в тесте")),
}));

import { App } from "./App";

describe("App", () => {
  it("собирает макет окна: лента, библиотека, страница, панель, строка состояния", async () => {
    render(<App />);
    expect(screen.getByRole("tablist", { name: "Лента" })).toBeInTheDocument();
    expect(screen.getByRole("complementary", { name: "Библиотека" })).toBeInTheDocument();
    expect(screen.getByTestId("page-a4")).toBeInTheDocument();
    expect(screen.getByRole("complementary", { name: "Панель документа" })).toBeInTheDocument();
    expect(screen.getByRole("status", { name: "Строка состояния" })).toBeInTheDocument();
    expect(await screen.findByText("Ядро недоступно")).toBeInTheDocument();
  });

  it("переключает светлую и тёмную темы", () => {
    render(<App />);
    const before = document.documentElement.dataset["theme"];
    fireEvent.click(screen.getByRole("tab", { name: "Вид" }));
    fireEvent.click(screen.getByRole("button", { name: /тема$/ }));
    const after = document.documentElement.dataset["theme"];
    expect(after).not.toBe(before);
    expect(["light", "dark"]).toContain(after);
  });

  it("открывает и закрывает окно «О программе»", async () => {
    render(<App />);
    fireEvent.click(screen.getByRole("tab", { name: "Файл" }));
    fireEvent.click(screen.getByRole("button", { name: "О программе" }));
    expect(screen.getByRole("dialog", { name: "Редакция" })).toBeInTheDocument();
    expect(await screen.findByRole("alert")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Закрыть" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });
});
