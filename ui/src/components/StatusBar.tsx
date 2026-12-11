import { useEffect, useState } from "react";
import { appInfo as defaultLoadAppInfo } from "../core/api";
import type { AppInfo } from "../core/types";

// Строка состояния (ТЗ 10). На этапе 0 показывает версию, ОС и WebView (S0-03).
export interface StatusBarProps {
  loadAppInfo?: () => Promise<AppInfo>;
}

const ENGINE_TITLE: Record<AppInfo["webview"]["engine"], string> = {
  webview2: "WebView2",
  webkitgtk: "WebKitGTK",
};

type State = { kind: "loading" } | { kind: "ready"; info: AppInfo } | { kind: "unavailable" };

export function StatusBar({ loadAppInfo = defaultLoadAppInfo }: StatusBarProps) {
  const [state, setState] = useState<State>({ kind: "loading" });

  useEffect(() => {
    let alive = true;
    loadAppInfo().then(
      (info) => {
        if (alive) setState({ kind: "ready", info });
      },
      () => {
        if (alive) setState({ kind: "unavailable" });
      },
    );
    return () => {
      alive = false;
    };
  }, [loadAppInfo]);

  return (
    <footer className="status-bar" role="status" aria-label="Строка состояния">
      <span>Стр. 1 из 1</span>
      <span className="status-spacer" />
      {state.kind === "loading" && <span>Загрузка…</span>}
      {state.kind === "unavailable" && <span>Ядро недоступно</span>}
      {state.kind === "ready" && (
        <>
          <span data-testid="app-version">Редакция {state.info.appVersion}</span>
          <span>{state.info.osRelease}</span>
          <span>
            {ENGINE_TITLE[state.info.webview.engine]} {state.info.webview.version}
          </span>
        </>
      )}
    </footer>
  );
}
