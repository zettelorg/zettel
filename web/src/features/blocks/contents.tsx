import { createContext, use, useMemo, type ReactNode } from "react";

import type { HeadingLevel } from "@/api/types";
import { HeadingList } from "@/ui/shown/contents/HeadingList";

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
    const text = line.map((piece) => words(piece, sources)).join("").trim();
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

/** The block that lists the headings of its page. */
export function ContentsLeaf() {
  const contents = use(Shown);
  if (contents === null) return <p className="contents-none">The headings of the page</p>;
  return (
    <HeadingList
      headings={contents.headings}
      onLead={({ index }) => contents.lead(index)}
    />
  );
}
