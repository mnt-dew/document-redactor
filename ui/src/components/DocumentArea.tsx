// Центральная область: страница A4 (ТЗ 9, 10). На этапе 0 — пустая страница-заглушка;
// раскладку страниц даёт ядро (ADR-0001, прототип P-1).
export function DocumentArea() {
  return (
    <main className="document-area" aria-label="Документ">
      <div className="page" data-testid="page-a4" aria-label="Страница 1">
        <div className="page-body" />
      </div>
    </main>
  );
}
