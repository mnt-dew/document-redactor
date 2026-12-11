// Левая панель «Библиотека» (ТЗ 10, LIB-*). На этапе 0 — заглушка.
export function LibraryPanel() {
  return (
    <aside className="side-panel library-panel" aria-label="Библиотека">
      <h2 className="panel-title">Библиотека</h2>
      <input
        type="search"
        className="panel-search"
        placeholder="Поиск"
        aria-label="Поиск по библиотеке"
        disabled
      />
      <p className="panel-empty">Библиотека пуста</p>
    </aside>
  );
}
