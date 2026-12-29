import "./blocks.css";
import "./parts.css";

import { useMemo, type ReactNode } from "react";

import { cx } from "@/ui";

import { MoreBelow, useDrawn } from "./drawn";
import { Folded, useFolds } from "./folds";
import { looksOf } from "./looks";
import type { BlockSources, ReadBlock } from "./sources";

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
  /** From top to bottom, as a `PageBody`, a `VersionBody` or a `PublicPage` has them. */
  blocks: readonly ReadBlock[];
  sources: BlockSources;
  className?: string;
}

/**
 * The text of a page, to read: every block from top to bottom. Of a long page a first part, and
 * more as the reader comes to its end, so that 20,000 blocks are never drawn in one go. The reader
 * can fold a toggle, as its writer can.
 */
export function Blocks({ blocks, sources, className }: BlocksProps) {
  const looks = useMemo(() => looksOf(blocks), [blocks]);
  const { shown, left, more } = useDrawn(blocks.length);
  const folds = useFolds();
  return (
    <BlockText className={className}>
      <Folded blocks={blocks} looks={looks} sources={sources} folds={folds} from={0} to={shown} />
      <MoreBelow left={left} onMore={more} />
    </BlockText>
  );
}
