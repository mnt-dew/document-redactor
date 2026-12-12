// Статистика задержек для критерия K3 (ADR-0001: p95 ≤ 50 мс, p99 ≤ 100 мс).

export const K3_P95_MS = 50;
export const K3_P99_MS = 100;

export interface Percentiles {
  count: number;
  p50: number;
  p95: number;
  p99: number;
  max: number;
  mean: number;
}

/** Перцентиль по рангу (nearest-rank): наименьшее значение, не меньше которого p % выборки. */
export function percentile(sorted: readonly number[], p: number): number {
  if (sorted.length === 0) return 0;
  const rank = Math.ceil((p / 100) * sorted.length);
  const i = Math.min(sorted.length - 1, Math.max(0, rank - 1));
  return sorted[i] ?? 0;
}

function round(v: number): number {
  return Math.round(v * 10) / 10;
}

export function summarize(values: readonly number[]): Percentiles {
  const sorted = [...values].sort((a, b) => a - b);
  const sum = sorted.reduce((s, v) => s + v, 0);
  return {
    count: sorted.length,
    p50: round(percentile(sorted, 50)),
    p95: round(percentile(sorted, 95)),
    p99: round(percentile(sorted, 99)),
    max: round(sorted[sorted.length - 1] ?? 0),
    mean: round(sorted.length > 0 ? sum / sorted.length : 0),
  };
}

/** K3 пройден: есть замеры и оба перцентиля в пределах порога. */
export function k3Passed(s: Percentiles): boolean {
  return s.count > 0 && s.p95 <= K3_P95_MS && s.p99 <= K3_P99_MS;
}
