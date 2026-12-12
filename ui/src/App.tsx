import { useCallback, useEffect, useState } from "react";
import { Ribbon } from "./components/Ribbon";
import { LibraryPanel } from "./components/LibraryPanel";
import { DocumentArea } from "./components/DocumentArea";
import { InspectorPanel } from "./components/InspectorPanel";
import { StatusBar, type StatusBarProps } from "./components/StatusBar";
import { AboutDialog } from "./components/AboutDialog";

type Theme = "light" | "dark";

function initialTheme(): Theme {
  return typeof window.matchMedia === "function" &&
    window.matchMedia("(prefers-color-scheme: dark)").matches
    ? "dark"
    : "light";
}

export type AppProps = StatusBarProps;

// Макет главного окна по ТЗ 10: лента, библиотека, страница, правая панель, строка состояния.
export function App(props: AppProps) {
  const [theme, setTheme] = useState<Theme>(initialTheme);
  const [aboutOpen, setAboutOpen] = useState(false);
  const closeAbout = useCallback(() => {
    setAboutOpen(false);
  }, []);

  useEffect(() => {
    document.documentElement.dataset["theme"] = theme;
  }, [theme]);

  return (
    <div className="app">
      <Ribbon
        theme={theme}
        onToggleTheme={() => {
          setTheme((t) => (t === "dark" ? "light" : "dark"));
        }}
        onAbout={() => {
          setAboutOpen(true);
        }}
      />
      <div className="workspace">
        <LibraryPanel />
        <DocumentArea />
        <InspectorPanel />
      </div>
      <StatusBar {...props} />
      {aboutOpen && <AboutDialog onClose={closeAbout} />}
    </div>
  );
}
