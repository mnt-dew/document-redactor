import { lazy, Suspense, useState } from "react";
import { parseProtoParams, type ProtoMode } from "../proto/params";

// Прототипы этапа 0 — только в режиме разработки (`pnpm tauri dev`, ядро с feature `proto`):
// постраничный вид с самопроверкой (S0-22) и редактор, вариант C1 (S0-23). В сборке
// `import.meta.env.DEV` = false: модули прототипов, ProseMirror и шрифты не попадают в пакет
// (Vite убирает недостижимый import()).
const ProtoLayoutView = import.meta.env.DEV
  ? lazy(() => import("../proto/ProtoLayoutView").then((m) => ({ default: m.ProtoLayoutView })))
  : null;
const ProtoEditorView = import.meta.env.DEV
  ? lazy(() => import("../proto/ProtoEditorView").then((m) => ({ default: m.ProtoEditorView })))
  : null;

const MODE_TITLES: Record<ProtoMode, string> = {
  layout: "Прототип раскладки (S0-22)",
  edit: "Прототип редактора (S0-23)",
};

// Центральная область: страница A4 (ТЗ 9, 10). На этапе 0 — пустая страница-заглушка;
// раскладку страниц даёт ядро (ADR-0001, прототип P-1). В режиме разработки кнопки (или
// параметр адреса `?proto=layout` / `?proto=edit`) открывают прототипы.
export function DocumentArea() {
  const [params] = useState(() => parseProtoParams(window.location.search));
  const [proto, setProto] = useState<ProtoMode | null>(
    params.open && ProtoLayoutView !== null ? params.mode : null,
  );

  const View = proto === "edit" ? ProtoEditorView : proto === "layout" ? ProtoLayoutView : null;

  return (
    <main className="document-area" aria-label="Документ">
      {ProtoLayoutView && (
        <div className="document-area-bar">
          {(Object.keys(MODE_TITLES) as ProtoMode[]).map((mode) => (
            <button
              key={mode}
              type="button"
              aria-pressed={proto === mode}
              onClick={() => {
                setProto((v) => (v === mode ? null : mode));
              }}
            >
              {proto === mode ? "Закрыть прототип" : MODE_TITLES[mode]}
            </button>
          ))}
        </div>
      )}
      {proto && View ? (
        <Suspense fallback={<p className="proto-info">Загрузка прототипа…</p>}>
          <View initial={params} />
        </Suspense>
      ) : (
        <div className="page" data-testid="page-a4" aria-label="Страница 1">
          <div className="page-body" />
        </div>
      )}
    </main>
  );
}
