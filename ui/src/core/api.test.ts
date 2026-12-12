// Сверка обёрток api.ts со списком команд ядра (ADR-0003 п. 4): каждая команда из
// generated/commands.json имеет обёртку, каждая обёртка вызывает ровно одну команду.
import { beforeEach, describe, expect, it, vi } from "vitest";

const { invoke } = vi.hoisted(() => ({
  invoke: vi.fn<(command: string, args?: unknown) => Promise<unknown>>(() =>
    Promise.resolve(undefined),
  ),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import * as api from "./api";
import commands from "./generated/commands.json";

type Wrapper = (...args: unknown[]) => Promise<unknown>;

function wrappers(): [string, Wrapper][] {
  const entries: [string, unknown][] = Object.entries(api);
  return entries.filter((entry): entry is [string, Wrapper] => typeof entry[1] === "function");
}

describe("api.ts ↔ commands.json", () => {
  beforeEach(() => {
    invoke.mockClear();
  });

  it("commands.json — непустой список строк без повторов", () => {
    expect(commands.length).toBeGreaterThan(0);
    expect(new Set(commands).size).toBe(commands.length);
  });

  it("каждая обёртка вызывает ровно одну команду ядра", async () => {
    for (const [name, wrapper] of wrappers()) {
      invoke.mockClear();
      await wrapper();
      expect(invoke, `обёртка ${name}`).toHaveBeenCalledTimes(1);
    }
  });

  it("множество команд в обёртках совпадает с commands.json", async () => {
    const called: string[] = [];
    for (const [, wrapper] of wrappers()) {
      invoke.mockClear();
      await wrapper();
      for (const call of invoke.mock.calls) called.push(call[0]);
    }
    expect(new Set(called).size, "две обёртки вызывают одну команду").toBe(called.length);
    expect([...called].sort()).toEqual([...commands].sort());
  });
});
