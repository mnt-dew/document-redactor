// Прототип P-1, вариант C1 (S0-23; RISK-1, ED-1, NFR-2; ADR-0001): редактируемый постраничный
// вид на ProseMirror. Символ вставляется сразу; изменённые абзацы асинхронно уходят в ядро
// (proto_layout_update), ответ применяется как декорации (разрывы строк, word-spacing,
// положение абзацев на страницах). Замер задержки ввода (K3) и отчёт в JSON.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { TextSelection } from "prosemirror-state";
import { DecorationSet, EditorView } from "prosemirror-view";
import { protoExportPdf, protoLayoutClose, protoLayoutOpen, protoLayoutUpdate } from "../core/api";
import {
  isCoreError,
  type LayoutDelta,
  type LayoutPatch,
  type PageGeometry,
  type PageLayout,
  type ProtoDocument,
  type ProtoLayoutDocument,
  type ProtoPdfExport,
} from "../core/types";
import { buildDecorations, DecorationUpdater } from "./editor/decorations";
import { docFromLayout, paragraphsOf } from "./editor/docModel";
import {
  compareGeometry,
  expectedOf,
  type GeometryResult,
  type LineSample,
} from "./editor/geometryCheck";
import { summarize } from "./editor/latency";
import {
  applyDelta,
  linesByParagraph,
  PAGE_GAP_PX,
  pageStridePx,
  type PlacedLine,
} from "./editor/layoutStore";
import { createEditorState, layoutKey, setLayoutDecorations } from "./editor/plugins";
import {
  blockedKind,
  buildInputReport,
  type CspViolation,
  type InputReport,
} from "./editor/report";
import { paragraphAttrs } from "./editor/schema";
import { LayoutSync, type SyncResult } from "./editor/sync";
import { emuToPx } from "./layoutModel";
import { loadFonts } from "./measure";
import type { ProtoParams } from "./params";
import "../styles/fonts.css";
import "../styles/proto.css";
import "../styles/proto-editor.css";

export interface EditorApi {
  open: (document: ProtoDocument) => Promise<ProtoLayoutDocument>;
  update: (patch: LayoutPatch) => Promise<LayoutDelta>;
  close: (sessionId: string) => Promise<void>;
  /** Экспорт сеанса в PDF (S0-24). */
  exportPdf: (sessionId: string) => Promise<ProtoPdfExport>;
}

const DEFAULT_API: EditorApi = {
  open: protoLayoutOpen,
  update: protoLayoutUpdate,
  close: protoLayoutClose,
  exportPdf: protoExportPdf,
};

const DOCUMENT_TITLES: Record<ProtoDocument, string> = {
  contract100: "Договор, 100+ страниц",
  contractShort: "Договор, короткий",
};

/** Текст автоввода (обезличенный). */
const AUTO_TEXT = "Стороны договорились о нижеследующем. ";
/** Автоввод: число символов и интервал между ними (≈ 10 символов в секунду). */
const AUTO_COUNT = 200;
const AUTO_INTERVAL_MS = 100;
/** Мета транзакции автоввода: время «нажатия» (performance.now()). */
const INPUT_TIME_META = "rdk-input-time";

type LoadState =
  | { kind: "loading" }
  | { kind: "error"; message: string }
  | { kind: "ready"; doc: ProtoLayoutDocument };

interface Samples {
  input: number[];
  core: number[];
  roundTrip: number[];
  apply: number[];
  queue: number[];
  frame: number[];
  changedPages: number[];
}

function emptySamples(): Samples {
  return { input: [], core: [], roundTrip: [], apply: [], queue: [], frame: [], changedPages: [] };
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

/**
 * Прямоугольник символа после позиции `pos` (Range по тексту DOM). Не coordsAtPos: на границе
 * строки позиция совпадает с виджетом-разрывом, и положение курсора там неоднозначно.
 */
function charRect(view: EditorView, pos: number): DOMRect | null {
  const at = view.domAtPos(pos, 1);
  let node: Node | null = at.node;
  let offset = at.offset;
  if (!(node instanceof Text)) {
    // Граница элементов (марки, виджеты): первый текст после позиции, кроме виджетов.
    node = node.childNodes[offset] ?? null;
    while (node && !(node instanceof Text)) {
      node =
        node instanceof HTMLElement && node.classList.contains("pl-break")
          ? node.nextSibling
          : node.firstChild;
    }
    offset = 0;
  }
  if (!(node instanceof Text) || offset >= node.length) return null;
  const range = document.createRange();
  range.setStart(node, offset);
  // Суррогатная пара — два code unit.
  const code = node.data.charCodeAt(offset);
  range.setEnd(node, Math.min(node.length, offset + (code >= 0xd800 && code < 0xdc00 ? 2 : 1)));
  return range.getBoundingClientRect();
}

/** Строки абзацев документа в порядке документа (для проверки геометрии). */
function geometrySamples(
  view: EditorView,
  lines: ReadonlyMap<string, readonly PlacedLine[]>,
  geometry: PageGeometry,
  origin: DOMRect,
): LineSample[] {
  const samples: LineSample[] = [];
  const marginLeft = emuToPx(geometry.marginLeftEmu);
  view.state.doc.forEach((node, offset) => {
    const own = lines.get(paragraphAttrs(node).id);
    if (!own) return;
    for (const line of own) {
      const { box } = line;
      const base = offset + 1;
      const toLocal = (r: { left: number; right: number; top: number; bottom: number }) => ({
        left: r.left - origin.left,
        right: r.right - origin.left,
        top: r.top - origin.top,
        bottom: r.bottom - origin.top,
      });
      const visible = box.bodyEnd > box.start;
      const first = visible ? charRect(view, base + box.start) : null;
      const last = visible ? charRect(view, base + box.bodyEnd - 1) : null;
      samples.push({
        paragraphId: box.paragraphId,
        start: box.start,
        ...expectedOf(line, marginLeft),
        first: first ? toLocal(first) : null,
        last: last ? toLocal(last) : null,
        checkRight: !box.hyphen,
      });
    }
  });
  return samples;
}

export interface ProtoEditorViewProps {
  initial: ProtoParams;
  api?: EditorApi;
}

export function ProtoEditorView({ initial, api = DEFAULT_API }: ProtoEditorViewProps) {
  const [docKind, setDocKind] = useState<ProtoDocument>(initial.document);
  const [state, setState] = useState<LoadState>({ kind: "loading" });
  const [pageCount, setPageCount] = useState(0);
  const [statsText, setStatsText] = useState("");
  const [report, setReport] = useState<InputReport | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const hostRef = useRef<HTMLDivElement>(null);
  const ribbonRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const syncRef = useRef<LayoutSync | null>(null);
  const pagesRef = useRef<PageLayout[]>([]);
  const linesRef = useRef<Map<string, PlacedLine[]>>(new Map());
  const samplesRef = useRef<Samples>(emptySamples());
  const cspRef = useRef<CspViolation[]>([]);
  const geometryRef = useRef<GeometryResult | null>(null);

  // Нарушения CSP (ADR-0003 п. 6): только директива и тип, без адресов и текста.
  useEffect(() => {
    const onViolation = (e: SecurityPolicyViolationEvent) => {
      if (cspRef.current.length < 50) {
        cspRef.current.push({
          directive: e.effectiveDirective,
          blocked: blockedKind(e.blockedURI),
        });
      }
    };
    document.addEventListener("securitypolicyviolation", onViolation);
    return () => {
      document.removeEventListener("securitypolicyviolation", onViolation);
    };
  }, []);

  // Открытие документа (сеанс ядра) и его закрытие при смене документа или уходе.
  useEffect(() => {
    let alive = true;
    let sessionId: string | null = null;
    api.open(docKind).then(
      (doc) => {
        sessionId = doc.sessionId;
        if (alive) setState({ kind: "ready", doc });
        else void api.close(doc.sessionId).catch(() => undefined);
      },
      (e: unknown) => {
        if (alive) {
          setState({ kind: "error", message: isCoreError(e) ? e.message : "Ядро недоступно" });
        }
      },
    );
    return () => {
      alive = false;
      if (sessionId) void api.close(sessionId).catch(() => undefined);
    };
  }, [docKind, api]);

  const doc = state.kind === "ready" ? state.doc : null;

  const refreshStats = useCallback(() => {
    const s = summarize(samplesRef.current.input);
    setStatsText(
      s.count === 0
        ? "Задержка ввода: замеров нет — печатайте в документе"
        : `Задержка ввода (${String(s.count)}): p50 ${String(s.p50)} мс, p95 ${String(s.p95)} мс, p99 ${String(s.p99)} мс`,
    );
  }, []);

  // Редактор: создаётся после загрузки документа.
  useEffect(() => {
    const host = hostRef.current;
    if (!doc || !host) return;
    const geometry = doc.geometry;
    pagesRef.current = doc.layout.pages;
    linesRef.current = linesByParagraph(doc.layout.pages, geometry);
    samplesRef.current = emptySamples();
    geometryRef.current = null;
    setPageCount(doc.layout.pages.length);
    setReport(null);
    refreshStats();

    const pmDoc = docFromLayout(doc);
    const initialSet = buildDecorations(pmDoc, linesRef.current);
    let lastInput: number | null = null;
    let statsTimer: ReturnType<typeof setTimeout> | null = null;
    const scheduleStats = () => {
      statsTimer ??= setTimeout(() => {
        statsTimer = null;
        refreshStats();
      }, 300);
    };

    const updater = new DecorationUpdater();
    const onResult = (r: SyncResult) => {
      const view = viewRef.current;
      if (!view) return;
      const t0 = performance.now();
      pagesRef.current = applyDelta(pagesRef.current, r.delta);
      linesRef.current = linesByParagraph(pagesRef.current, geometry);
      const sent = new Map(paragraphsOf(r.sentDoc).map((n) => [paragraphAttrs(n).id, n]));
      const previous = layoutKey.getState(view.state) ?? DecorationSet.empty;
      const set = updater.apply(
        view.state.doc,
        linesRef.current,
        r.delta.changedPages,
        (id, node) => {
          const s = sent.get(id);
          return s === node || (s?.eq(node) ?? false);
        },
        previous,
      );
      view.dispatch(setLayoutDecorations(view.state, set));
      const samples = samplesRef.current;
      const applied = performance.now();
      samples.apply.push(applied - t0);
      samples.core.push(r.delta.timings.totalUs / 1000);
      samples.roundTrip.push(r.roundTripMs);
      samples.changedPages.push(r.delta.changedPages.length);
      setPageCount(r.delta.pageCount);
      if (r.inputs.length > 0) {
        for (const t of r.inputs) samples.queue.push(r.sentAt - t);
        // Кадр, в котором браузер нарисует новую раскладку.
        requestAnimationFrame(() => {
          const now = performance.now();
          samples.frame.push(now - applied);
          for (const t of r.inputs) samples.input.push(now - t);
          scheduleStats();
        });
      }
    };

    const sync = new LayoutSync({
      sessionId: doc.sessionId,
      initialDoc: pmDoc,
      update: api.update,
      onResult,
      onError: (e: unknown) => {
        setMessage(
          `Раскладка остановлена: ${isCoreError(e) ? e.message : "ядро недоступно"}. Откройте документ заново.`,
        );
      },
    });
    syncRef.current = sync;

    const markInput = (_v: EditorView, e: Event) => {
      lastInput = e.timeStamp;
      return false;
    };
    const view = new EditorView(host, {
      state: createEditorState(pmDoc, initialSet, () => linesRef.current),
      attributes: { class: "pl-editor", spellcheck: "false", "aria-label": "Текст документа" },
      handleDOMEvents: { keydown: markInput, paste: markInput, cut: markInput, drop: markInput },
      dispatchTransaction(tr) {
        const next = view.state.apply(tr);
        view.updateState(next);
        if (tr.docChanged) {
          // Нажатие, вызвавшее правку (не старше секунды: иначе это не ввод с клавиатуры).
          const meta = tr.getMeta(INPUT_TIME_META) as number | undefined;
          const input =
            meta ??
            (lastInput !== null && performance.now() - lastInput < 1000 ? lastInput : undefined);
          lastInput = null;
          sync.docChanged(next.doc, input);
        }
      },
    });
    viewRef.current = view;
    return () => {
      if (statsTimer) clearTimeout(statsTimer);
      sync.close();
      view.destroy();
      viewRef.current = null;
      syncRef.current = null;
    };
  }, [doc, api, refreshStats]);

  /** Автоввод: печатает символы с интервалом в абзац на первой или последней странице. */
  const autoType = useCallback(async (where: "first" | "last") => {
    const view = viewRef.current;
    if (!view) return;
    setBusy(true);
    setMessage(null);
    try {
      const paragraphs = paragraphsOf(view.state.doc);
      // Первая страница — абзац с текстом после заголовков; последняя — предпоследний абзац.
      const index =
        where === "first" ? Math.min(5, paragraphs.length - 1) : Math.max(0, paragraphs.length - 2);
      let pos = 0;
      view.state.doc.forEach((node, offset, i) => {
        if (i === index) pos = offset + 1 + Math.floor(node.content.size / 2);
      });
      view.focus();
      view.dispatch(
        view.state.tr.setSelection(TextSelection.create(view.state.doc, pos)).scrollIntoView(),
      );
      for (let i = 0; i < AUTO_COUNT; i++) {
        await sleep(AUTO_INTERVAL_MS);
        const v = viewRef.current;
        if (!v) break;
        const ch = AUTO_TEXT.charAt(i % AUTO_TEXT.length);
        // Время «нажатия» — момент перед вставкой символа.
        const t = performance.now();
        v.dispatch(v.state.tr.insertText(ch).setMeta(INPUT_TIME_META, t));
      }
    } finally {
      setBusy(false);
    }
  }, []);

  const checkGeometry = useCallback(async () => {
    const view = viewRef.current;
    const ribbon = ribbonRef.current;
    if (!view || !ribbon || !doc) return;
    setBusy(true);
    try {
      await loadFonts();
      const result = compareGeometry(
        geometrySamples(view, linesRef.current, doc.geometry, ribbon.getBoundingClientRect()),
      );
      geometryRef.current = { lines: result.lines, mismatches: result.mismatches.slice(0, 200) };
      setMessage(
        `Геометрия: строк ${String(result.lines)}, расхождений больше 1 px: ${String(result.mismatches.length)}`,
      );
    } finally {
      setBusy(false);
    }
  }, [doc]);

  const makeReport = useCallback(() => {
    if (!doc) return;
    const sync = syncRef.current;
    setReport(
      buildInputReport({
        document: docKind,
        pages: pagesRef.current.length,
        engineVersion: doc.layout.engineVersion,
        environment: {
          userAgent: navigator.userAgent,
          devicePixelRatio: window.devicePixelRatio,
          createdAt: new Date().toISOString(),
        },
        samples: samplesRef.current,
        requests: sync?.requests ?? 0,
        staleResponses: sync?.staleResponses ?? 0,
        geometry: geometryRef.current,
        cspViolations: [...cspRef.current],
      }),
    );
  }, [doc, docKind]);

  /** Экспорт текущего состояния сеанса (с правками) в PDF (S0-24): путь к файлу — в строке
   * сообщения. */
  const exportPdf = useCallback(async () => {
    if (!doc) return;
    setBusy(true);
    try {
      const r = await api.exportPdf(doc.sessionId);
      setMessage(`PDF сохранён (страниц: ${String(r.pageCount)}): ${r.path}`);
    } catch (e: unknown) {
      setMessage(`PDF не сохранён: ${isCoreError(e) ? e.message : "ядро недоступно"}`);
    } finally {
      setBusy(false);
    }
  }, [doc, api]);

  const reportJson = useMemo(() => (report ? JSON.stringify(report, null, 2) : ""), [report]);

  const copyReport = () => {
    navigator.clipboard.writeText(reportJson).then(
      () => {
        setMessage("Отчёт скопирован");
      },
      () => {
        setMessage("Не удалось скопировать: выделите текст отчёта и нажмите Ctrl+C");
      },
    );
  };

  const geometry = doc?.geometry;
  const pageW = geometry ? emuToPx(geometry.widthEmu) : 0;
  const pageH = geometry ? emuToPx(geometry.heightEmu) : 0;
  const stride = geometry ? pageStridePx(geometry) : 0;

  return (
    <section className="proto-layout" aria-label="Прототип редактора">
      <div className="proto-toolbar" role="toolbar" aria-label="Прототип редактора">
        <label>
          Документ{" "}
          <select
            value={docKind}
            disabled={busy}
            onChange={(e) => {
              setDocKind(e.target.value === "contractShort" ? "contractShort" : "contract100");
              setState({ kind: "loading" });
              setMessage(null);
            }}
          >
            {(Object.keys(DOCUMENT_TITLES) as ProtoDocument[]).map((d) => (
              <option key={d} value={d}>
                {DOCUMENT_TITLES[d]}
              </option>
            ))}
          </select>
        </label>
        <button type="button" disabled={!doc || busy} onClick={() => void autoType("first")}>
          Автоввод: стр. 1
        </button>
        <button type="button" disabled={!doc || busy} onClick={() => void autoType("last")}>
          Автоввод: последняя стр.
        </button>
        <button type="button" disabled={!doc || busy} onClick={() => void checkGeometry()}>
          Проверка геометрии
        </button>
        <button type="button" disabled={!doc} onClick={makeReport}>
          Отчёт K3
        </button>
        <button type="button" disabled={!doc || busy} onClick={() => void exportPdf()}>
          Экспорт в PDF
        </button>
        {doc && <span className="proto-info">Страниц: {pageCount}</span>}
        <span className="proto-info" data-testid="latency-stats">
          {statsText}
        </span>
      </div>

      {message && (
        <p className="proto-info" role="status">
          {message}
        </p>
      )}
      {report && (
        <div className="proto-report" aria-label="Отчёт K3">
          <p data-testid="k3-summary">
            {report.k3.passed ? "K3 пройден" : "K3 не пройден или замеров нет"}
            {`; p95 ${String(report.input.p95)} мс, p99 ${String(report.input.p99)} мс (замеров: ${String(report.input.count)})`}
          </p>
          <button type="button" onClick={copyReport}>
            Скопировать отчёт JSON
          </button>
          <textarea
            className="proto-report-json"
            readOnly
            value={reportJson}
            aria-label="Отчёт JSON"
          />
        </div>
      )}
      {state.kind === "loading" && <p className="proto-info">Раскладка…</p>}
      {state.kind === "error" && (
        <p className="proto-info" role="alert">
          {state.message}
        </p>
      )}
      {doc && geometry && (
        <div className="pl-scroll">
          <div
            ref={ribbonRef}
            className="pl-ribbon"
            style={{
              width: `${String(pageW)}px`,
              height: `${String(Math.max(0, pageCount * stride - PAGE_GAP_PX))}px`,
            }}
          >
            {Array.from({ length: pageCount }, (_, i) => (
              <div
                key={i}
                className="pl-page"
                aria-hidden="true"
                style={{
                  top: `${String(i * stride)}px`,
                  width: `${String(pageW)}px`,
                  height: `${String(pageH)}px`,
                }}
              />
            ))}
            <div
              ref={hostRef}
              className="pl-editor-host"
              style={{
                left: `${String(emuToPx(geometry.marginLeftEmu))}px`,
                width: `${String(emuToPx(geometry.widthEmu - geometry.marginLeftEmu - geometry.marginRightEmu))}px`,
              }}
            />
          </div>
        </div>
      )}
    </section>
  );
}
