import { useState } from "react";

// Правая панель (ТЗ 10): Структура, История, Правки, Свойства. На этапе 0 — заглушка.
const SECTIONS = ["Структура", "История", "Правки", "Свойства"] as const;
type Section = (typeof SECTIONS)[number];

export function InspectorPanel() {
  const [active, setActive] = useState<Section>("Структура");
  return (
    <aside className="side-panel inspector-panel" aria-label="Панель документа">
      <div className="inspector-tabs" role="tablist" aria-label="Разделы панели">
        {SECTIONS.map((s) => (
          <button
            key={s}
            type="button"
            role="tab"
            aria-selected={s === active}
            className="inspector-tab"
            onClick={() => {
              setActive(s);
            }}
          >
            {s}
          </button>
        ))}
      </div>
      <div role="tabpanel" aria-label={active}>
        <p className="panel-empty">Документ не открыт</p>
      </div>
    </aside>
  );
}
