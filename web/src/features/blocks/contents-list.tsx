import "./contents.css";

import { useMemo } from "react";

import type { Contents } from "./contents";
import { mentioned, pageName } from "./inline";
import { LEVELS } from "./looks";
import type { BlockSources, ReadBlock, ReadInline } from "./sources";

interface Heading {
  /** Which block of the text it is. */
  index: number;
  level: number;
  text: string;
}

/** What a piece says where it stands (`inline.tsx`), without its marks. */
function words(piece: ReadInline, sources: BlockSources): string {
  switch (piece.type) {
    case "text":
      return piece.text;
    case "line_break":
      return " ";
    case "mention":
      return `@${mentioned(piece, sources)}`;
    case "page_link":
      return pageName(piece.page_id, sources);
  }
}

function headingsOf(blocks: readonly ReadBlock[], sources: BlockSources): Heading[] {
  return blocks.flatMap(({ content }, index) => {
    if (content.type !== "heading") return [];
    const line: readonly ReadInline[] = content.text;
    const text = line
      .map((piece) => words(piece, sources))
      .join("")
      .trim();
    return text === "" ? [] : [{ index, level: LEVELS[content.level], text }];
  });
}

/** The headings of a text, as the editor lists them (`editor/ui/contents/HeadingList.tsx`). */
export function ContentsList({ blocks, sources, lead }: Contents) {
  const headings = useMemo(() => headingsOf(blocks, sources), [blocks, sources]);
  if (headings.length === 0) return null;
  const largest = Math.min(...headings.map(({ level }) => level));
  return (
    <nav aria-label="Headings of this page" className="rb-contents">
      <ul>
        {headings.map(({ index, level, text }) => (
          <li key={index} data-deep={level - largest} dir="auto">
            <button type="button" onClick={() => lead(index)}>
              {text}
            </button>
          </li>
        ))}
      </ul>
    </nav>
  );
}
