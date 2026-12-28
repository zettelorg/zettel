import "./blocks.css";
import "./parts.css";

import { useMemo, type ReactNode } from "react";

import type { Block } from "@/api/types";
import { cx } from "@/ui";

import { BlockView } from "./block";
import { MoreBelow, useDrawn } from "./drawn";
import { ALONE, looksOf } from "./looks";
import type { BlockSources } from "./sources";

export interface BlockTextProps {
  children: ReactNode;
  className?: string | undefined;
}

/**
 * What blocks are drawn in: it gives them their type and their look. Put `BlockView`s into it, or
 * anything that holds them.
 */
export function BlockText({ children, className }: BlockTextProps) {
  return <div className={cx("rb", className)}>{children}</div>;
}

export interface BlocksProps {
  /** From top to bottom, as a `PageBody` or a `VersionBody` has them. */
  blocks: readonly Block[];
  sources: BlockSources;
  className?: string;
}

/**
 * The text of a page, to read: every block from top to bottom. Of a long page a first part, and
 * more as the reader comes to its end, so that 20,000 blocks are never drawn in one go.
 */
export function Blocks({ blocks, sources, className }: BlocksProps) {
  const looks = useMemo(() => looksOf(blocks), [blocks]);
  const { shown, left, more } = useDrawn(blocks.length);
  return (
    <BlockText className={className}>
      {blocks.slice(0, shown).map((block, at) => (
        // A stored text is not changed while it is shown, so the place of a block names it.
        <BlockView key={at} block={block} look={looks[at] ?? ALONE} sources={sources} />
      ))}
      <MoreBelow left={left} onMore={more} />
    </BlockText>
  );
}
