import { lazy, Suspense, useState } from "react";
import { parseProtoParams } from "../proto/params";

// Прототип постраничного вида (S0-22) — только в режиме разработки (`pnpm tauri dev`, ядро
// с feature `proto`). В сборке `import.meta.env.DEV` = false: модуль прототипа и его шрифты
// не попадают в пакет (Vite убирает недостижимый import()).
const ProtoLayoutView = import.meta.env.DEV
  ? lazy(() => import("../proto/ProtoLayoutView").then((m) => ({ default: m.ProtoLayoutView })))
  : null;

// Центральная область: страница A4 (ТЗ 9, 10). На этапе 0 — пустая страница-заглушка;
// раскладку страниц даёт ядро (ADR-0001, прототип P-1). В режиме разработки кнопка (или
// параметр адреса `?proto=layout`) открывает прототип с самопроверкой.
export function DocumentArea() {
  const [params] = useState(() => parseProtoParams(window.location.search));
  const [proto, setProto] = useState(params.open && ProtoLayoutView !== null);

  return (
    <main className="document-area" aria-label="Документ">
      {ProtoLayoutView && (
        <div className="document-area-bar">
          <button
            type="button"
            aria-pressed={proto}
            onClick={() => {
              setProto((v) => !v);
            }}
          >
            {proto ? "Закрыть прототип раскладки" : "Прототип раскладки (S0-22)"}
          </button>
        </div>
      )}
      {proto && ProtoLayoutView ? (
        <Suspense fallback={<p className="proto-info">Загрузка прототипа…</p>}>
          <ProtoLayoutView initial={params} />
        </Suspense>
      ) : (
        <div className="page" data-testid="page-a4" aria-label="Страница 1">
          <div className="page-body" />
        </div>
      )}
    </main>
  );
}
