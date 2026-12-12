import { describe, expect, it } from "vitest";
import { k3Passed, percentile, summarize } from "./latency";
import { blockedKind, buildInputReport } from "./report";

describe("перцентили задержки (K3)", () => {
  it("nearest-rank", () => {
    const v = Array.from({ length: 100 }, (_, i) => i + 1); // 1…100
    expect(percentile(v, 50)).toBe(50);
    expect(percentile(v, 95)).toBe(95);
    expect(percentile(v, 99)).toBe(99);
    expect(percentile(v, 100)).toBe(100);
    expect(percentile([7], 99)).toBe(7);
    expect(percentile([], 50)).toBe(0);
  });

  it("сводка не зависит от порядка замеров", () => {
    const s = summarize([30, 10, 20, 40]);
    expect(s).toEqual({ count: 4, p50: 20, p95: 40, p99: 40, max: 40, mean: 25 });
  });

  it("порог K3: p95 ≤ 50 мс и p99 ≤ 100 мс", () => {
    expect(k3Passed(summarize([]))).toBe(false);
    expect(k3Passed(summarize(Array.from({ length: 100 }, () => 20)))).toBe(true);
    const slowTail = [
      ...Array.from({ length: 94 }, () => 20),
      ...Array.from({ length: 6 }, () => 60),
    ];
    expect(k3Passed(summarize(slowTail))).toBe(false);
  });
});

describe("отчёт", () => {
  it("числа и окружение, без текста", () => {
    const r = buildInputReport({
      document: "contract100",
      pages: 108,
      engineVersion: "rdk-layout 0.1.0",
      environment: { userAgent: "UA", devicePixelRatio: 1, createdAt: "2026-12-12T00:00:00Z" },
      samples: {
        input: [10, 20],
        core: [1],
        roundTrip: [5],
        apply: [2],
        queue: [3],
        frame: [4],
        changedPages: [1],
      },
      requests: 2,
      staleResponses: 0,
      geometry: null,
      cspViolations: [{ directive: "style-src-attr", blocked: "inline" }],
    });
    expect(r.k3.passed).toBe(true);
    expect(r.input.count).toBe(2);
    expect(r.cspViolations).toHaveLength(1);
  });

  it("адрес заблокированного ресурса сводится к схеме", () => {
    expect(blockedKind("inline")).toBe("inline");
    expect(blockedKind("https://example.org/a?b")).toBe("https:");
    expect(blockedKind("")).toBe("other");
  });
});
