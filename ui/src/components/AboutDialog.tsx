import { useEffect, useRef, useState } from "react";
import {
  appInfo as defaultLoadAppInfo,
  fontLicenses as defaultLoadFontLicenses,
} from "../core/api";
import type { AppInfo, FontLicense } from "../core/types";
import { isCoreError } from "../core/types";

// Окно «О программе» (план этапа 0, S0-09): название, версии, поставляемые шрифты и их
// лицензии. OFL 1.1 требует прикладывать к шрифтам уведомление о правах и текст лицензии —
// тексты читает ядро из ресурсов пакета (команда `font_licenses`).
export interface AboutDialogProps {
  onClose: () => void;
  loadAppInfo?: () => Promise<AppInfo>;
  loadFontLicenses?: () => Promise<FontLicense[]>;
}

type Load<T> =
  { kind: "loading" } | { kind: "ready"; value: T } | { kind: "error"; message: string };

function useLoad<T>(load: () => Promise<T>, fallback: string): Load<T> {
  const [state, setState] = useState<Load<T>>({ kind: "loading" });
  useEffect(() => {
    let alive = true;
    load().then(
      (value) => {
        if (alive) setState({ kind: "ready", value });
      },
      (e: unknown) => {
        if (alive) setState({ kind: "error", message: isCoreError(e) ? e.message : fallback });
      },
    );
    return () => {
      alive = false;
    };
  }, [load, fallback]);
  return state;
}

const FOCUSABLE =
  'button:not([disabled]), summary, a[href], input:not([disabled]), [tabindex]:not([tabindex="-1"])';

/** Ловушка фокуса: Tab с последнего элемента — на первый, Shift+Tab с первого — на последний. */
export function trapTab(e: KeyboardEvent, container: HTMLElement): void {
  const items = Array.from(container.querySelectorAll<HTMLElement>(FOCUSABLE));
  const first = items[0];
  const last = items[items.length - 1];
  if (!first || !last) return;
  const active = document.activeElement;
  const inside = active instanceof Node && container.contains(active);
  if (e.shiftKey && (!inside || active === first)) {
    e.preventDefault();
    last.focus();
  } else if (!e.shiftKey && (!inside || active === last)) {
    e.preventDefault();
    first.focus();
  }
}

export function AboutDialog({
  onClose,
  loadAppInfo = defaultLoadAppInfo,
  loadFontLicenses = defaultLoadFontLicenses,
}: AboutDialogProps) {
  const info = useLoad(loadAppInfo, "Ядро недоступно");
  const licenses = useLoad(loadFontLicenses, "Не удалось получить тексты лицензий шрифтов");
  const closeRef = useRef<HTMLButtonElement>(null);
  const dialogRef = useRef<HTMLDivElement>(null);

  // Модальное окно (aria-modal): фокус при открытии — на «Закрыть», Tab и Shift+Tab не
  // выходят за пределы окна, Esc закрывает, после закрытия фокус возвращается назад.
  // Нативный <dialog> + showModal() не используется: в jsdom (Vitest) его нет.
  useEffect(() => {
    const previous = document.activeElement;
    closeRef.current?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        onClose();
      } else if (e.key === "Tab" && dialogRef.current) {
        trapTab(e, dialogRef.current);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
      if (previous instanceof HTMLElement) previous.focus();
    };
  }, [onClose]);

  return (
    <div className="modal-backdrop">
      <div
        ref={dialogRef}
        className="modal about-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="about-title"
      >
        <h2 id="about-title" className="about-title">
          Редакция
        </h2>
        {info.kind === "ready" && (
          <p data-testid="about-version">
            Версия {info.value.appVersion} (ядро {info.value.coreVersion})
          </p>
        )}
        {info.kind === "error" && <p>{info.message}</p>}

        <h3 className="about-section">Шрифты</h3>
        <p>
          Программа поставляется со шрифтами по лицензии SIL Open Font License 1.1. Тексты лицензий
          и сведения об источниках шрифтов установлены вместе с программой (каталог licenses/fonts).
        </p>
        {licenses.kind === "loading" && <p>Загрузка…</p>}
        {licenses.kind === "error" && <p role="alert">{licenses.message}</p>}
        {licenses.kind === "ready" && (
          <ul className="about-fonts">
            {licenses.value.map((font) => (
              <li key={font.families.join(", ")}>
                <div className="about-font-name">
                  {font.families.join(", ")} {font.version}
                </div>
                <div>Лицензия: {font.license}</div>
                <pre className="about-notice">{font.notice}</pre>
                <details>
                  <summary>Текст лицензии</summary>
                  <pre className="about-license">{font.text}</pre>
                </details>
              </li>
            ))}
          </ul>
        )}

        <div className="modal-actions">
          <button ref={closeRef} type="button" className="ribbon-command" onClick={onClose}>
            Закрыть
          </button>
        </div>
      </div>
    </div>
  );
}
