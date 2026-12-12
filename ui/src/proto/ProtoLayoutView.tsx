// Прототип P-1 (S0-22; RISK-1, ED-1; ADR-0001): постраничный вид только для чтения по
// раскладке ядра, масштаб 50–200 % (K6) и геометрическая самопроверка (K1) с отчётом в JSON.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { protoLayoutClose, protoLayoutOpen } from "../core/api";
import { isCoreError, type ProtoDocument, type ProtoLayoutDocument } from "../core/types";
import { buildPages } from "./layoutModel";
import { loadFonts, measureLines, nextFrames } from "./measure";
import type { ProtoParams } from "./params";
import { ProtoPages } from "./ProtoPages";
import {
  buildReport,
  checkCoverage,
  clampZoom,
  compareLines,
  type CompareResult,
  type SelfCheckReport,
  ZOOM_LEVELS,
} from "./selfCheck";
import "../styles/fonts.css";
import "../styles/proto.css";

const DOCUMENT_TITLES: Record<ProtoDocument, string> = {
  contract100: "Договор, 100+ страниц",
  contractShort: "Договор, короткий",
};

type LoadState =
  | { kind: "loading" }
  | { kind: "error"; message: string }
  | { kind: "ready"; doc: ProtoLayoutDocument };

export interface ProtoLayoutViewProps {
  initial: ProtoParams;
  load?: (document: ProtoDocument) => Promise<ProtoLayoutDocument>;
  /** Закрытие сеанса раскладки (S0-23): виду только для чтения сеанс не нужен. */
  close?: (sessionId: string) => Promise<void>;
}

function percent(zoom: number): string {
  return `${String(Math.round(zoom * 100))} %`;
}

export function ProtoLayoutView({
  initial,
  load = protoLayoutOpen,
  close = protoLayoutClose,
}: ProtoLayoutViewProps) {
  const [docKind, setDocKind] = useState<ProtoDocument>(initial.document);
  const [zoom, setZoom] = useState(() => clampZoom(initial.zoom));
  const [state, setState] = useState<LoadState>({ kind: "loading" });
  const [running, setRunning] = useState(false);
  const [report, setReport] = useState<SelfCheckReport | null>(null);
  const [copied, setCopied] = useState<string | null>(null);
  const [checkError, setCheckError] = useState<string | null>(null);
  const pagesRef = useRef<HTMLDivElement>(null);
  const autoRun = useRef(initial.selfCheck);

  useEffect(() => {
    let alive = true;
    load(docKind).then(
      (doc) => {
        void close(doc.sessionId).catch(() => undefined);
        if (alive) setState({ kind: "ready", doc });
      },
      (e: unknown) => {
        if (alive) {
          setState({
            kind: "error",
            message: isCoreError(e) ? e.message : "Ядро недоступно",
          });
        }
      },
    );
    return () => {
      alive = false;
    };
  }, [docKind, load, close]);

  const doc = state.kind === "ready" ? state.doc : null;
  const pages = useMemo(() => (doc ? buildPages(doc) : []), [doc]);
  const lines = useMemo(() => pages.flatMap((p) => p.lines), [pages]);

  const runSelfCheck = useCallback(
    async (zooms: readonly number[]) => {
      const root = pagesRef.current;
      if (!doc || !root) return;
      setRunning(true);
      setCopied(null);
      setCheckError(null);
      const restore = zoom;
      try {
        const coverage = checkCoverage(doc);
        const fonts = await loadFonts();
        const runs: CompareResult[] = [];
        for (const z of zooms) {
          setZoom(z);
          await nextFrames();
          runs.push(compareLines(lines, measureLines(root, z), z));
        }
        setReport(
          buildReport({
            document: docKind,
            engineVersion: doc.layout.engineVersion,
            fontSetHash: doc.layout.fontSetHash,
            pages: doc.layout.pages.length,
            environment: {
              userAgent: navigator.userAgent,
              devicePixelRatio: window.devicePixelRatio,
              createdAt: new Date().toISOString(),
              fonts,
            },
            coverage,
            runs,
          }),
        );
      } catch {
        // Подробности ошибки не показываем и не журналируем: в них может оказаться текст.
        setCheckError("Самопроверка не выполнена: ошибка при замере строк");
      } finally {
        setZoom(restore);
        setRunning(false);
      }
    },
    [doc, docKind, lines, zoom],
  );

  // Автозапуск по параметру адреса (`selfcheck=1|all`) — один раз после загрузки.
  useEffect(() => {
    if (!doc || autoRun.current === "none") return;
    const mode = autoRun.current;
    autoRun.current = "none";
    void runSelfCheck(mode === "all" ? ZOOM_LEVELS : [zoom]);
  }, [doc, runSelfCheck, zoom]);

  const reportJson = useMemo(() => (report ? JSON.stringify(report, null, 2) : ""), [report]);

  const copyReport = () => {
    navigator.clipboard.writeText(reportJson).then(
      () => {
        setCopied("Отчёт скопирован");
      },
      () => {
        setCopied("Не удалось скопировать: выделите текст отчёта и нажмите Ctrl+C");
      },
    );
  };

  return (
    <section className="proto-layout" aria-label="Прототип постраничного вида">
      <div className="proto-toolbar" role="toolbar" aria-label="Прототип раскладки">
        <label>
          Документ{" "}
          <select
            value={docKind}
            disabled={running}
            onChange={(e) => {
              setDocKind(e.target.value === "contractShort" ? "contractShort" : "contract100");
              setState({ kind: "loading" });
              setReport(null);
            }}
          >
            {(Object.keys(DOCUMENT_TITLES) as ProtoDocument[]).map((d) => (
              <option key={d} value={d}>
                {DOCUMENT_TITLES[d]}
              </option>
            ))}
          </select>
        </label>
        <label>
          Масштаб{" "}
          <select
            aria-label="Масштаб"
            value={String(zoom)}
            disabled={running}
            onChange={(e) => {
              setZoom(clampZoom(Number(e.target.value)));
            }}
          >
            {ZOOM_LEVELS.map((z) => (
              <option key={z} value={String(z)}>
                {percent(z)}
              </option>
            ))}
          </select>
        </label>
        <button type="button" disabled={!doc || running} onClick={() => void runSelfCheck([zoom])}>
          Самопроверка
        </button>
        <button
          type="button"
          disabled={!doc || running}
          onClick={() => void runSelfCheck(ZOOM_LEVELS)}
        >
          Самопроверка 50–200 %
        </button>
        {doc && (
          <span className="proto-info">
            Страниц: {doc.layout.pages.length}; раскладка{" "}
            {(doc.layout.timings.totalUs / 1000).toFixed(1)} мс
          </span>
        )}
      </div>

      {report && (
        <div className="proto-report" aria-label="Отчёт самопроверки">
          <p data-testid="selfcheck-summary">
            {report.passed ? "K1 пройден" : "K1 не пройден"}
            {"; "}
            {report.zoomInvariant ? "переносы при масштабе не меняются" : "переносы меняются"}
            {"; расхождений: "}
            {report.runs.map((r) => `${percent(r.zoom)} — ${String(r.mismatchCount)}`).join(", ")}
          </p>
          <button type="button" onClick={copyReport}>
            Скопировать отчёт JSON
          </button>
          {copied && <span className="proto-info"> {copied}</span>}
          <textarea
            className="proto-report-json"
            readOnly
            value={reportJson}
            aria-label="Отчёт JSON"
          />
        </div>
      )}

      {checkError && (
        <p className="proto-info" role="alert">
          {checkError}
        </p>
      )}
      {state.kind === "loading" && <p className="proto-info">Раскладка…</p>}
      {state.kind === "error" && (
        <p className="proto-info" role="alert">
          {state.message}
        </p>
      )}
      <div ref={pagesRef}>
        <ProtoPages pages={pages} zoom={zoom} />
      </div>
    </section>
  );
}
