import { useState } from "react";

// Лента по ТЗ 10. На этапе 0 — статичная заглушка: команды неактивны.
export interface RibbonTab {
  id: string;
  title: string;
  commands: readonly string[];
}

export const RIBBON_TABS: readonly RibbonTab[] = [
  { id: "file", title: "Файл", commands: ["Создать", "Открыть", "Сохранить", "Экспорт"] },
  { id: "home", title: "Главная", commands: ["Вставить", "Шрифт", "Абзац", "Стили"] },
  { id: "insert", title: "Вставка", commands: ["Таблица", "Рисунок", "Сноска"] },
  { id: "layout", title: "Макет", commands: ["Поля", "Ориентация", "Размер"] },
  { id: "references", title: "Ссылки", commands: ["Оглавление", "Перекрёстная ссылка"] },
  { id: "review", title: "Рецензирование", commands: ["Правописание", "Режим правок"] },
  {
    id: "changes",
    title: "Изменения",
    commands: [
      "Зафиксировать редакцию",
      "Создать проект",
      "Сравнить",
      "Сформировать изменения",
      "Конструктор правок",
      "Сводная редакция",
      "Редакция на дату",
      "Проверить документ",
    ],
  },
  { id: "view", title: "Вид", commands: ["Масштаб", "Панели"] },
];

export interface RibbonProps {
  theme: "light" | "dark";
  onToggleTheme: () => void;
  /** Открыть окно «О программе» (вкладка «Файл»). */
  onAbout: () => void;
}

export function Ribbon({ theme, onToggleTheme, onAbout }: RibbonProps) {
  const [activeId, setActiveId] = useState<string>("home");
  const active = RIBBON_TABS.find((t) => t.id === activeId) ?? RIBBON_TABS[0];

  return (
    <header className="ribbon">
      <div className="ribbon-tabs" role="tablist" aria-label="Лента">
        {RIBBON_TABS.map((tab) => (
          <button
            key={tab.id}
            type="button"
            role="tab"
            id={`ribbon-tab-${tab.id}`}
            aria-selected={tab.id === activeId}
            aria-controls="ribbon-panel"
            className={tab.id === "changes" ? "ribbon-tab ribbon-tab-accent" : "ribbon-tab"}
            onClick={() => {
              setActiveId(tab.id);
            }}
          >
            {tab.title}
          </button>
        ))}
      </div>
      <div
        className="ribbon-panel"
        id="ribbon-panel"
        role="tabpanel"
        aria-labelledby={active ? `ribbon-tab-${active.id}` : undefined}
      >
        {active?.commands.map((cmd) => (
          <button key={cmd} type="button" className="ribbon-command" disabled>
            {cmd}
          </button>
        ))}
        {active?.id === "file" && (
          <button type="button" className="ribbon-command" onClick={onAbout}>
            О программе
          </button>
        )}
        {active?.id === "view" && (
          <button type="button" className="ribbon-command" onClick={onToggleTheme}>
            {theme === "dark" ? "Светлая тема" : "Тёмная тема"}
          </button>
        )}
      </div>
    </header>
  );
}
