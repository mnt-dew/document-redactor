import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { AboutDialog } from "./AboutDialog";
import type { AppInfo, FontLicense } from "../core/types";

const INFO: AppInfo = {
  appVersion: "0.1.0",
  coreVersion: "0.1.1",
  os: "windows",
  osRelease: "Windows 11 (26100)",
  webview: { engine: "webview2", version: "131.0.2903.70" },
  fontSetHash: "",
};

const LICENSES: FontLicense[] = [
  {
    families: ["PT Astra Serif"],
    version: "1.003",
    license: "SIL Open Font License 1.1",
    notice: "Copyright (c) 2016, RPA RusBITech",
    text: "Copyright (c) 2016, RPA RusBITech\n\nSIL OPEN FONT LICENSE Version 1.1 - 26 February 2007\n",
  },
  {
    families: ["Liberation Sans", "Liberation Mono"],
    version: "2.1.5",
    license: "SIL Open Font License 1.1",
    notice: "Copyright (c) 2012 Red Hat, Inc.",
    text: "Copyright (c) 2012 Red Hat, Inc.\n\nSIL OPEN FONT LICENSE Version 1.1\n",
  },
];

function renderDialog(loadFontLicenses = () => Promise.resolve(LICENSES)) {
  const onClose = vi.fn();
  render(
    <AboutDialog
      onClose={onClose}
      loadAppInfo={() => Promise.resolve(INFO)}
      loadFontLicenses={loadFontLicenses}
    />,
  );
  return onClose;
}

describe("AboutDialog", () => {
  it("показывает название, версии, шрифты, уведомления о правах и тексты лицензий", async () => {
    renderDialog();
    const dialog = screen.getByRole("dialog", { name: "Редакция" });
    expect(await within(dialog).findByTestId("about-version")).toHaveTextContent(
      "Версия 0.1.0 (ядро 0.1.1)",
    );
    expect(await within(dialog).findByText("PT Astra Serif 1.003")).toBeInTheDocument();
    expect(within(dialog).getByText("Liberation Sans, Liberation Mono 2.1.5")).toBeInTheDocument();
    expect(within(dialog).getAllByText("Лицензия: SIL Open Font License 1.1")).toHaveLength(2);
    expect(within(dialog).getByText("Copyright (c) 2016, RPA RusBITech")).toBeInTheDocument();
    expect(within(dialog).getAllByText("Текст лицензии")).toHaveLength(2);
    expect(within(dialog).getByText(/26 February 2007/)).toBeInTheDocument();
  });

  it("сообщает об ошибке ядра его текстом", async () => {
    renderDialog(() =>
      Promise.reject(
        // Ошибка ядра — объект { code, message } (CoreError).
        Object.assign(new Error(), {
          code: "not_found",
          message: "Не найдены тексты лицензий шрифтов. Переустановите программу",
        }),
      ),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Не найдены тексты лицензий шрифтов. Переустановите программу",
    );
  });

  it("закрывается кнопкой и клавишей Esc; фокус на кнопке «Закрыть»", async () => {
    const onClose = renderDialog();
    const close = screen.getByRole("button", { name: "Закрыть" });
    expect(close).toHaveFocus();
    fireEvent.click(close);
    fireEvent.keyDown(window, { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(2);
    await screen.findByText("PT Astra Serif 1.003");
  });

  it("держит фокус внутри окна: Tab и Shift+Tab переходят по кругу", async () => {
    renderDialog();
    await screen.findByText("PT Astra Serif 1.003");
    const close = screen.getByRole("button", { name: "Закрыть" });
    const summaries = screen.getAllByText("Текст лицензии");
    const first = summaries[0];
    expect(first).toBeDefined();
    if (!first) return;
    // С последнего элемента («Закрыть») Tab ведёт на первый.
    close.focus();
    fireEvent.keyDown(window, { key: "Tab" });
    expect(first).toHaveFocus();
    // С первого Shift+Tab ведёт на последний.
    fireEvent.keyDown(window, { key: "Tab", shiftKey: true });
    expect(close).toHaveFocus();
    // Фокус вне окна возвращается в окно.
    close.blur();
    fireEvent.keyDown(window, { key: "Tab" });
    expect(first).toHaveFocus();
  });

  it("возвращает фокус на исходный элемент после закрытия", () => {
    const opener = document.createElement("button");
    document.body.append(opener);
    opener.focus();
    const { unmount } = render(
      <AboutDialog
        onClose={vi.fn()}
        loadAppInfo={() => Promise.resolve(INFO)}
        loadFontLicenses={() => new Promise(() => undefined)}
      />,
    );
    expect(screen.getByRole("button", { name: "Закрыть" })).toHaveFocus();
    unmount();
    expect(opener).toHaveFocus();
    opener.remove();
  });
});
