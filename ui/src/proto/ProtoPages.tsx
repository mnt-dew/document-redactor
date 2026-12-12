// Отрисовка страниц и строк из LayoutResult (S0-22; ADR-0001, вариант C). Каждая строка —
// абсолютно позиционированный блок с white-space: pre: браузер ничего не переносит,
// выравнивание по ширине — построчным word-spacing из раскладки ядра.
//
// Стили задаются через свойство style React, то есть через CSSOM (element.style), а не
// атрибутом style в разметке: CSP style-src для этого 'unsafe-inline' не требует
// (ADR-0003 п. 6, проверка из P-1).
import { memo, type CSSProperties } from "react";
import type { RenderLine, RenderPage, Segment } from "./layoutModel";

function segmentStyle(s: Segment): CSSProperties {
  return {
    fontFamily: s.style.fontFamily,
    fontSize: `${String(s.style.fontSizePx)}px`,
    fontWeight: s.style.bold ? 700 : 400,
    fontStyle: s.style.italic ? "italic" : "normal",
    // CSS растягивает и U+00A0, ядро и Word — нет.
    ...(s.kind === "nbsp" ? { wordSpacing: 0 } : {}),
  };
}

const Line = memo(function Line({ line }: { line: RenderLine }) {
  const style: CSSProperties = {
    left: `${String(line.leftPx)}px`,
    top: `${String(line.topPx)}px`,
    height: `${String(line.heightPx)}px`,
    lineHeight: `${String(line.heightPx)}px`,
    wordSpacing: `${String(line.wordSpacingPx)}px`,
  };
  return (
    <div className="proto-line" data-line-key={line.key} style={style}>
      <span className="proto-line-baseline" data-line-baseline="" />
      <span className="proto-line-text" data-line-text="">
        {line.segments.map((s, i) => (
          <span key={i} style={segmentStyle(s)}>
            {s.text}
          </span>
        ))}
      </span>
    </div>
  );
});

export interface ProtoPagesProps {
  pages: readonly RenderPage[];
  zoom: number;
}

/**
 * Страницы с масштабом (K6): масштаб — только transform: scale() страницы, строки и их
 * позиции не пересчитываются. Рамка вокруг страницы занимает размер с учётом масштаба,
 * чтобы прокрутка шла по видимому размеру.
 */
export function ProtoPages({ pages, zoom }: ProtoPagesProps) {
  return (
    <div className="proto-pages">
      {pages.map((page) => (
        <div
          key={page.index}
          className="proto-page-frame"
          style={{
            width: `${String(page.widthPx * zoom)}px`,
            height: `${String(page.heightPx * zoom)}px`,
          }}
        >
          <div
            className="proto-page"
            data-page-index={page.index}
            aria-label={`Страница ${String(page.index + 1)}`}
            style={{
              width: `${String(page.widthPx)}px`,
              height: `${String(page.heightPx)}px`,
              transform: `scale(${String(zoom)})`,
            }}
          >
            {page.lines.map((line) => (
              <Line key={line.key} line={line} />
            ))}
          </div>
        </div>
      ))}
    </div>
  );
}
