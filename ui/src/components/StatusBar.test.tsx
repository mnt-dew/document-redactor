import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { StatusBar } from "./StatusBar";
import type { AppInfo } from "../core/types";

const INFO: AppInfo = {
  appVersion: "0.1.0",
  coreVersion: "0.1.0",
  os: "windows",
  osRelease: "Windows 11 (26100)",
  webview: { engine: "webview2", version: "131.0.2903.70" },
  fontSetHash: "",
};

describe("StatusBar", () => {
  it("показывает версию, ОС и WebView из ядра", async () => {
    render(<StatusBar loadAppInfo={() => Promise.resolve(INFO)} />);
    expect(await screen.findByTestId("app-version")).toHaveTextContent("Редакция 0.1.0");
    expect(screen.getByText("Windows 11 (26100)")).toBeInTheDocument();
    expect(screen.getByText("WebView2 131.0.2903.70")).toBeInTheDocument();
  });

  it("сообщает, если ядро недоступно", async () => {
    render(<StatusBar loadAppInfo={() => Promise.reject(new Error("нет ядра"))} />);
    expect(await screen.findByText("Ядро недоступно")).toBeInTheDocument();
  });
});
