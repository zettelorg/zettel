import { type ReactNode, useId, useLayoutEffect, useRef, useState } from "react";

import { BlockView } from "./block";
import { ALONE, type Look } from "./looks";
import type { BlockSources, ReadBlock } from "./sources";

/** Where what is below the block at `at` ends: at the next block that is not deeper than it. */
function endBelow(blocks: readonly ReadBlock[], at: number, to: number): number {
  const indent = blocks[at]?.indent ?? 0;
  let end = at + 1;
  while (end < to && (blocks[end]?.indent ?? 0) > indent) end += 1;
  return end;
}

interface BelowProps {
  id: string;
  isOpen: boolean;
  onFound: () => void;
  children: ReactNode;
}

/**
 * What is below a toggle. Folded, it is hidden from everybody: it is not drawn, a screen reader
 * does not read it and Tab does not go into it. Only the search of the browser still finds a word
 * in it, where the browser can do that, and then the toggle opens.
 */
function Below({ id, isOpen, onFound, children }: BelowProps) {
  const place = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const element = place.current;
    if (isOpen || element === null) return undefined;
    // React knows `hidden` as yes or no. A browser that does not know this word takes it for yes.
    element.setAttribute("hidden", "until-found");
    element.addEventListener("beforematch", onFound);
    return () => element.removeEventListener("beforematch", onFound);
  }, [isOpen, onFound]);
  return (
    <div ref={place} id={id} hidden={!isOpen}>
      {children}
    </div>
  );
}

/** Which toggles the reader has folded, by their places in the text. Kept nowhere. */
export function useFolds() {
  const id = useId();
  const [closed, setClosed] = useState<ReadonlySet<number>>(new Set());
  /** Turns the toggle at `at`, or opens it. */
  const set = (at: number, to: "other" | "open") =>
    setClosed((was) => {
      const now = new Set(was);
      if (!now.delete(at) && to === "other") now.add(at);
      return now;
    });
  return { id, closed, set };
}

export interface FoldedProps {
  blocks: readonly ReadBlock[];
  looks: readonly Look[];
  sources: BlockSources;
  folds: ReturnType<typeof useFolds>;
  /** Which of the blocks: `[from, to)`. */
  from: number;
  to: number;
}

/**
 * Blocks from top to bottom, each toggle with the blocks below it in an element of their own that
 * the reader folds and unfolds. The text is a flat list, in which what is deeper than a toggle and
 * follows it is below it.
 */
export function Folded({ from, to, ...text }: FoldedProps) {
  const { blocks, looks, sources, folds } = text;
  const rows: ReactNode[] = [];
  let next = from;
  while (next < to) {
    const at = next;
    const block = blocks[at];
    if (block === undefined) break;
    next = block.content.type === "toggle" ? endBelow(blocks, at, to) : at + 1;
    const below = `${folds.id}${at}`;
    const isOpen = !folds.closed.has(at);
    const fold = next > at + 1 ? { isOpen, below, turn: () => folds.set(at, "other") } : undefined;
    rows.push(
      // A stored text is not changed while it is shown, so the place of a block names it.
      <BlockView key={at} block={block} look={looks[at] ?? ALONE} sources={sources} fold={fold} />,
    );
    if (fold !== undefined) {
      rows.push(
        <Below key={below} id={below} isOpen={isOpen} onFound={() => folds.set(at, "open")}>
          <Folded {...text} from={at + 1} to={next} />
        </Below>,
      );
    }
  }
  return rows;
}
