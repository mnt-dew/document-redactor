// Асинхронная отправка изменённых абзацев в ядро (S0-23; ADR-0001, вариант C1).
//
// - В полёте не больше одного запроса: нажатия, сделанные, пока ядро считает, объединяются в
//   следующий запрос (разница между документом, который знает ядро, и текущим).
// - Ответ, пришедший после новых правок, устарел для изменённых с тех пор абзацев: его дельта
//   всё равно применяется к страницам (дельты последовательны), а какие абзацы рисовать
//   заново, решает получатель по `sentDoc`; задержка этих нажатий считается по следующему
//   ответу.
// - После close() ответы отбрасываются (смена документа, закрытие прототипа).
import type { Node as PmNode } from "prosemirror-model";
import type { LayoutDelta, LayoutPatch } from "../../core/types";
import { diffDocs } from "./docModel";

export interface SyncResult {
  delta: LayoutDelta;
  /** Документ, по которому посчитан ответ (его знает ядро). */
  sentDoc: PmNode;
  /** После отправки документ успел измениться. */
  stale: boolean;
  /** Время нажатий (performance.now()), которые этот ответ показывает полностью. */
  inputs: number[];
  /** Время от отправки до ответа, мс. */
  roundTripMs: number;
  /** Момент отправки запроса (performance.now()): ожидание нажатий до отправки — для отчёта. */
  sentAt: number;
  /** Абзацев в запросе. */
  upserted: number;
}

export interface SyncOptions {
  sessionId: string;
  initialDoc: PmNode;
  update: (patch: LayoutPatch) => Promise<LayoutDelta>;
  onResult: (r: SyncResult) => void;
  onError: (e: unknown) => void;
  now?: () => number;
}

export class LayoutSync {
  private sentDoc: PmNode;
  private latest: PmNode;
  private inFlight = false;
  private pendingInputs: number[] = [];
  private closed = false;
  /** Отправлено запросов (для отчёта). */
  requests = 0;
  /** Ответов, пришедших после новых правок. */
  staleResponses = 0;

  constructor(private readonly opts: SyncOptions) {
    this.sentDoc = opts.initialDoc;
    this.latest = opts.initialDoc;
  }

  get busy(): boolean {
    return this.inFlight;
  }

  /** Документ изменился; `inputTime` — время нажатия, вызвавшего изменение. */
  docChanged(doc: PmNode, inputTime?: number): void {
    if (this.closed) return;
    this.latest = doc;
    if (inputTime !== undefined) this.pendingInputs.push(inputTime);
    this.flush();
  }

  close(): void {
    this.closed = true;
  }

  private flush(): void {
    if (this.inFlight || this.closed) return;
    const patch = diffDocs(this.opts.sessionId, this.sentDoc, this.latest);
    if (!patch) {
      // Документ вернулся к уже посчитанному (например, ввод и сразу отмена): раскладка
      // на экране верна.
      this.pendingInputs = [];
      return;
    }
    const requestDoc = this.latest;
    const inputs = this.pendingInputs;
    this.pendingInputs = [];
    this.inFlight = true;
    this.requests++;
    const now = this.opts.now ?? (() => performance.now());
    const started = now();
    this.opts.update(patch).then(
      (delta) => {
        this.inFlight = false;
        if (this.closed) return;
        this.sentDoc = requestDoc;
        const stale = this.latest !== requestDoc;
        if (stale) {
          this.staleResponses++;
          this.pendingInputs = inputs.concat(this.pendingInputs);
        }
        try {
          this.opts.onResult({
            delta,
            sentDoc: requestDoc,
            stale,
            inputs: stale ? [] : inputs,
            roundTripMs: now() - started,
            sentAt: started,
            upserted: patch.upsert.length,
          });
        } catch (e: unknown) {
          // Ответ не применился (например, разрыв в страницах дельты): интерфейс разошёлся с
          // ядром — дальше не отправляем и сообщаем об ошибке.
          this.closed = true;
          this.opts.onError(e);
          return;
        }
        this.flush();
      },
      (e: unknown) => {
        this.inFlight = false;
        if (this.closed) return;
        // Состояние ядра и интерфейса могло разойтись — дальше не отправляем.
        this.closed = true;
        this.opts.onError(e);
      },
    );
  }
}
