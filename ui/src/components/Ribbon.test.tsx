import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { Ribbon, RIBBON_TABS } from "./Ribbon";

describe("Ribbon", () => {
  it("содержит вкладки ленты по ТЗ 10", () => {
    render(<Ribbon theme="light" onToggleTheme={vi.fn()} onAbout={vi.fn()} />);
    const titles = screen.getAllByRole("tab").map((t) => t.textContent);
    expect(titles).toEqual([
      "Файл",
      "Главная",
      "Вставка",
      "Макет",
      "Ссылки",
      "Рецензирование",
      "Изменения",
      "Вид",
    ]);
    expect(RIBBON_TABS).toHaveLength(8);
  });

  it("вкладка «Изменения» содержит команды из ТЗ 10", () => {
    render(<Ribbon theme="light" onToggleTheme={vi.fn()} onAbout={vi.fn()} />);
    fireEvent.click(screen.getByRole("tab", { name: "Изменения" }));
    expect(screen.getByRole("tab", { name: "Изменения" })).toHaveAttribute("aria-selected", "true");
    for (const name of ["Зафиксировать редакцию", "Сформировать изменения", "Проверить документ"]) {
      expect(screen.getByRole("button", { name })).toBeDisabled();
    }
  });

  it("переключает тему на вкладке «Вид»", () => {
    const onToggle = vi.fn();
    render(<Ribbon theme="light" onToggleTheme={onToggle} onAbout={vi.fn()} />);
    fireEvent.click(screen.getByRole("tab", { name: "Вид" }));
    fireEvent.click(screen.getByRole("button", { name: "Тёмная тема" }));
    expect(onToggle).toHaveBeenCalledOnce();
  });

  it("открывает окно «О программе» на вкладке «Файл»", () => {
    const onAbout = vi.fn();
    render(<Ribbon theme="light" onToggleTheme={vi.fn()} onAbout={onAbout} />);
    fireEvent.click(screen.getByRole("tab", { name: "Файл" }));
    fireEvent.click(screen.getByRole("button", { name: "О программе" }));
    expect(onAbout).toHaveBeenCalledOnce();
  });
});
