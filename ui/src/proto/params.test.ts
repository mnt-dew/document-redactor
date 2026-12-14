import { describe, expect, it } from "vitest";
import { DEFAULT_PARAMS, parseProtoParams } from "./params";

describe("parseProtoParams", () => {
  it("пустая строка — значения по умолчанию", () => {
    expect(parseProtoParams("")).toEqual(DEFAULT_PARAMS);
  });

  it("открытие прототипа, документ, масштаб и самопроверка", () => {
    expect(parseProtoParams("?proto=layout&doc=contractShort&zoom=150&selfcheck=all")).toEqual({
      open: true,
      mode: "layout",
      document: "contractShort",
      zoom: 1.5,
      selfCheck: "all",
    });
    expect(parseProtoParams("?proto=layout&selfcheck=1").selfCheck).toBe("current");
  });

  it("редактор (S0-23)", () => {
    expect(parseProtoParams("?proto=edit")).toEqual({
      ...DEFAULT_PARAMS,
      open: true,
      mode: "edit",
    });
  });

  it("неизвестные значения не проходят", () => {
    const p = parseProtoParams("?proto=x&doc=C:/secret.docx&zoom=abc&selfcheck=yes");
    expect(p).toEqual(DEFAULT_PARAMS);
  });

  it("масштаб ограничен 50–200 %", () => {
    expect(parseProtoParams("?zoom=10").zoom).toBe(0.5);
    expect(parseProtoParams("?zoom=900").zoom).toBe(2);
  });
});
