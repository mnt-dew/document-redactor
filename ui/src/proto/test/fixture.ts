// Небольшой документ в форме ответа proto_layout_open для тестов прототипов (S0-22, S0-23).
// Числа подобраны вручную и не обязаны совпадать с раскладкой ядра.
import type { ProtoLayoutDocument } from "../../core/types";

export const PARA_1 = "00000000-0000-4000-8000-000000000001";
export const PARA_2 = "00000000-0000-4000-8000-000000000002";

/** Абзац из двух фрагментов на две строки (разрыв на мягком переносе) и пустой абзац. */
export function fixtureDocument(): ProtoLayoutDocument {
  return {
    sessionId: "layout-1",
    geometry: {
      widthEmu: 7_560_000,
      heightEmu: 10_692_000,
      marginTopEmu: 720_000,
      marginBottomEmu: 720_000,
      marginLeftEmu: 1_080_000,
      marginRightEmu: 360_000,
    },
    paragraphs: [
      {
        id: PARA_1,
        runs: [
          {
            text: "Цена 3\u00A0500\u00A0000 руб. ",
            fontFamily: "Times New Roman",
            layoutFamily: "PT Astra Serif",
            sizeHalfPt: 28,
            bold: false,
            italic: false,
          },
          {
            text: "пред\u00ADусмотрено жирным",
            fontFamily: "Times New Roman",
            layoutFamily: "PT Astra Serif",
            sizeHalfPt: 28,
            bold: true,
            italic: false,
          },
        ],
        strut: {
          fontFamily: "Times New Roman",
          layoutFamily: "PT Astra Serif",
          sizeHalfPt: 28,
          bold: false,
          italic: false,
        },
        align: "justify",
        firstLineIndentEmu: 450_000,
        lineSpacing240: 240,
        spaceBeforeEmu: 0,
        spaceAfterEmu: 0,
      },
      {
        id: PARA_2,
        runs: [],
        strut: {
          fontFamily: "Arial",
          layoutFamily: "Liberation Sans",
          sizeHalfPt: 24,
          bold: false,
          italic: true,
        },
        align: "left",
        firstLineIndentEmu: 0,
        lineSpacing240: 240,
        spaceBeforeEmu: 0,
        spaceAfterEmu: 0,
      },
    ],
    layout: {
      engineVersion: "0.1.0",
      fontSetHash: "ab".repeat(32),
      timings: { shapingUs: 10, breakingUs: 5, totalUs: 20 },
      pages: [
        {
          index: 0,
          lines: [
            {
              paragraphId: PARA_1,
              start: 0,
              end: 25,
              bodyEnd: 25,
              xEmu: 1_530_000,
              topEmu: 720_000,
              baselineEmu: 890_000,
              widthEmu: 952_500,
              heightEmu: 204_452,
              extraWordSpacingEmu: 19_050,
              hyphen: true,
            },
            {
              paragraphId: PARA_1,
              start: 25,
              end: 41,
              bodyEnd: 41,
              xEmu: 1_080_000,
              topEmu: 924_452,
              baselineEmu: 1_094_452,
              widthEmu: 476_250,
              heightEmu: 204_452,
              extraWordSpacingEmu: 0,
              hyphen: false,
            },
          ],
        },
        {
          index: 1,
          lines: [
            {
              paragraphId: PARA_2,
              start: 0,
              end: 0,
              bodyEnd: 0,
              xEmu: 1_080_000,
              topEmu: 720_000,
              baselineEmu: 890_000,
              widthEmu: 0,
              heightEmu: 204_452,
              extraWordSpacingEmu: 0,
              hyphen: false,
              emptyFont: {
                layoutFamily: "Liberation Sans",
                sizeHalfPt: 24,
                bold: false,
                italic: true,
              },
            },
          ],
        },
      ],
    },
  };
}
