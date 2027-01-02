import "./blocks.css";
import "./parts.css";

import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";

import { leadToTop } from "@/lib/focus";
import { cx } from "@/ui";

import { WithContents } from "./contents";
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
  const { shown, left, more, upTo } = useDrawn(blocks.length);
  const folds = useFolds(blocks);
  const place = useRef<HTMLDivElement>(null);
  /** A new one for each press, also on the same heading. */
  const [led, setLed] = useState<{ to: number } | null>(null);
  const latest = useRef({ folds, upTo });
  useEffect(() => {
    latest.current = { folds, upTo };
  });
  const lead = useCallback((to: number) => {
    latest.current.folds.show(to);
    latest.current.upTo(to);
    setLed({ to });
  }, []);
  const contents = useMemo(() => ({ blocks, sources, lead }), [blocks, sources, lead]);
  // Once it is drawn, and nothing hides it any more.
  useEffect(() => {
    if (led !== null) leadToTop(place.current?.querySelectorAll(".rb-blk")[led.to]);
  }, [led]);
  return (
    <WithContents value={contents}>
      <div ref={place}>
        <BlockText className={className}>
          <Folded
            blocks={blocks}
            looks={looks}
            sources={sources}
            folds={folds}
            from={0}
            to={shown}
          />
          <MoreBelow left={left} onMore={more} />
        </BlockText>
      </div>
    </WithContents>
  );
}
