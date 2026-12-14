// Отчёт замера задержки ввода (K3) редактируемого вида (S0-23). Текста документа в отчёте
// нет (NFR-5): только числа, окружение и идентификаторы абзацев синтетического корпуса.
import type { ProtoDocument } from "../../core/types";
import type { GeometryResult } from "./geometryCheck";
import { k3Passed, K3_P95_MS, K3_P99_MS, type Percentiles, summarize } from "./latency";

export interface CspViolation {
  directive: string;
  /** Тип заблокированного: inline, eval или схема адреса — без самого адреса и текста. */
  blocked: string;
}

export interface LatencySamples {
  /** От нажатия до кадра с применённой раскладкой, мс. */
  input: readonly number[];
  /** Время пересчёта в ядре (LayoutDelta.timings.totalUs), мс. */
  core: readonly number[];
  /** От отправки до ответа ядра (IPC + пересчёт), мс. */
  roundTrip: readonly number[];
  /** Применение ответа в интерфейсе (дельта, декорации), мс. */
  apply: readonly number[];
  /** От нажатия до отправки запроса, который его показал (ожидание запроса в полёте), мс. */
  queue: readonly number[];
  /** От конца применения ответа до кадра, мс. */
  frame: readonly number[];
  /** Изменённых страниц в ответе ядра. */
  changedPages: readonly number[];
}

export interface InputReport {
  kind: "rdk-input-latency";
  version: 1;
  document: ProtoDocument;
  pages: number;
  engineVersion: string;
  environment: { userAgent: string; devicePixelRatio: number; createdAt: string };
  k3: { thresholdP95Ms: number; thresholdP99Ms: number; passed: boolean };
  input: Percentiles;
  core: Percentiles;
  roundTrip: Percentiles;
  apply: Percentiles;
  queue: Percentiles;
  frame: Percentiles;
  changedPages: Percentiles;
  requests: number;
  staleResponses: number;
  geometry: GeometryResult | null;
  cspViolations: CspViolation[];
}

export function buildInputReport(args: {
  document: ProtoDocument;
  pages: number;
  engineVersion: string;
  environment: InputReport["environment"];
  samples: LatencySamples;
  requests: number;
  staleResponses: number;
  geometry: GeometryResult | null;
  cspViolations: CspViolation[];
}): InputReport {
  const input = summarize(args.samples.input);
  return {
    kind: "rdk-input-latency",
    version: 1,
    document: args.document,
    pages: args.pages,
    engineVersion: args.engineVersion,
    environment: args.environment,
    k3: { thresholdP95Ms: K3_P95_MS, thresholdP99Ms: K3_P99_MS, passed: k3Passed(input) },
    input,
    core: summarize(args.samples.core),
    roundTrip: summarize(args.samples.roundTrip),
    apply: summarize(args.samples.apply),
    queue: summarize(args.samples.queue),
    frame: summarize(args.samples.frame),
    changedPages: summarize(args.samples.changedPages),
    requests: args.requests,
    staleResponses: args.staleResponses,
    geometry: args.geometry,
    cspViolations: args.cspViolations,
  };
}

/** Тип заблокированного ресурса без адреса (в адресе могли бы оказаться данные). */
export function blockedKind(blockedURI: string): string {
  if (blockedURI === "inline" || blockedURI === "eval" || blockedURI === "wasm-eval") {
    return blockedURI;
  }
  const m = /^([a-z][a-z0-9+.-]*):/i.exec(blockedURI);
  return m?.[1] ? `${m[1].toLowerCase()}:` : "other";
}
