import { createContext, use, useMemo, type ReactNode } from "react";

import type { HeadingLevel } from "@/api/types";
import { UNREADABLE, UNTITLED } from "./inline";
import type { BlockSources, ReadBlock, ReadInline } from "./sources";

export const LEVELS: Record<HeadingLevel, number> = { one: 1, two: 2, three: 3 };

interface Heading {
  /** Which block of the text it is. */
  index: number;
  level: number;
  text: string;
}

/** The headings of the text that is shown, and the way to one of them. */
interface Contents {
  headings: readonly Heading[];
  lead: (index: number) => void;
}

/** Nothing where only a part of a text is shown, as where two versions are compared. */
const Shown = createContext<Contents | null>(null);

function words(piece: ReadInline, sources: BlockSources): string {
  if (piece.type === "text") return piece.text;
  if (piece.type !== "page_link") return " ";
  const page = piece.page_id === null ? null : sources.page(piece.page_id);
  return page === null ? UNREADABLE : page.title || UNTITLED;
}

function headingsOf(blocks: readonly ReadBlock[], sources: BlockSources): Heading[] {
  if (!blocks.some(({ content }) => content.type === "contents")) return [];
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

export interface WithContentsProps {
  blocks: readonly ReadBlock[];
  sources: BlockSources;
  /** Leads to the block with this number, and draws and unfolds first whatever that takes. */
  lead: (index: number) => void;
  children: ReactNode;
}

/** Tells every list of headings in a text what it lists. */
export function WithContents({ blocks, sources, lead, children }: WithContentsProps) {
  const headings = useMemo(() => headingsOf(blocks, sources), [blocks, sources]);
  const contents = useMemo(() => ({ headings, lead }), [headings, lead]);
  return <Shown value={contents}>{children}</Shown>;
}

/** The block that lists the headings of its page, as the editor does (`editor/ui/contents/HeadingList.tsx`). */
export function ContentsLeaf() {
  const contents = use(Shown);
  if (contents === null || contents.headings.length === 0) {
    return <p className="rb-contents">The headings of the page</p>;
  }
  const { headings, lead } = contents;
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
