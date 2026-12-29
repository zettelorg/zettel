import "./history.css";

import { ArrowUpDown, Minus, PenLine, Plus, UnfoldVertical, type LucideIcon } from "lucide-react";
import { useMemo, useState } from "react";

import type { BlockChange, CompareWith } from "@/api/types";
import {
  BlockText,
  BlockView,
  DRAWN_AT_ONCE,
  MoreBelow,
  useDrawn,
  type BlockSources,
} from "@/features/blocks";
import { Button, Icon, VisuallyHidden } from "@/ui";

import { foldedItems, linesOf, lookAlone, openedMore, type Line, type Mark } from "./changes";

export const markIcons: Record<Mark, LucideIcon> = {
  added: Plus,
  removed: Minus,
  changed: PenLine,
  moved: ArrowUpDown,
};

/**
 * What each mark is called. Compared with the version before, the marks say what this version
 * did. Compared with the page now, they say what was done since, which is what a restore undoes.
 */
export const markWords: Record<CompareWith, Record<Mark, string>> = {
  before: { added: "Added", removed: "Removed", changed: "Changed", moved: "Moved" },
  now: {
    added: "Added since",
    removed: "Removed since",
    changed: "Changed since",
    moved: "Moved since",
  },
};

/** What stands over the older words of a changed block. */
const beforeWords: Record<CompareWith, string> = {
  before: "Before this version",
  now: "In this version",
};

const whole = new Intl.NumberFormat();

interface LineViewProps {
  line: Line;
  compared: CompareWith;
  sources: BlockSources;
}

function LineView({ line, compared, sources }: LineViewProps) {
  const { mark, block, look, before } = line;
  if (mark === null) {
    return (
      <div className="hv-line">
        <BlockView block={block} look={look} sources={sources} />
      </div>
    );
  }
  // A picture does not say what changed in it: what is different in both texts is its source at first.
  const first = mark === "changed" ? "source" : "shown";
  return (
    <div className="hv-line" data-change={mark}>
      <span aria-hidden="true" className="hv-sign">
        <Icon icon={markIcons[mark]} size="sm" strokeWidth={2.2} />
      </span>
      <VisuallyHidden>{markWords[compared][mark]}: </VisuallyHidden>
      <BlockView block={block} look={look} sources={sources} first={first} />
      {before !== null && (
        <div className="hv-before">
          <span className="hv-before-label">{beforeWords[compared]}</span>
          <BlockView block={before} look={lookAlone(before)} sources={sources} first={first} />
        </div>
      )}
    </div>
  );
}

function Fold({ count, onOpen }: { count: number; onOpen: () => void }) {
  const next = Math.min(count, DRAWN_AT_ONCE);
  const all = whole.format(count);
  return (
    <div className="hv-fold">
      <Button
        size="sm"
        variant="ghost"
        iconStart={<Icon icon={UnfoldVertical} size="sm" />}
        onClick={onOpen}
      >
        {next === count
          ? `Show ${all} unchanged ${count === 1 ? "block" : "blocks"}`
          : `Show ${whole.format(next)} of ${all} unchanged blocks`}
      </Button>
    </div>
  );
}

export interface ChangedTextProps {
  /** As the server gives them: it has compared, and nothing is compared again here. */
  changes: readonly BlockChange[];
  compared: CompareWith;
  sources: BlockSources;
}

/**
 * The text of a page with what is different in it marked. Long runs of blocks that are the same
 * are folded, and of a long text a first part is drawn: a page can have 20,000 blocks.
 */
export function ChangedText({ changes, compared, sources }: ChangedTextProps) {
  const lines = useMemo(() => linesOf(changes), [changes]);
  const [opened, setOpened] = useState<ReadonlyMap<number, number>>(new Map());
  const items = useMemo(() => foldedItems(lines, opened), [lines, opened]);
  const { shown, left, more } = useDrawn(items.length);
  return (
    <BlockText className="hv">
      {items.slice(0, shown).map((item) =>
        item.is === "fold" ? (
          <Fold
            key={`fold-${item.key}`}
            count={item.count}
            onOpen={() => {
              setOpened((was) => openedMore(was, item.key));
              // What was in sight below the fold stays in sight.
              more();
            }}
          />
        ) : (
          <LineView key={item.at} line={item.line} compared={compared} sources={sources} />
        ),
      )}
      <MoreBelow left={left} onMore={more} />
    </BlockText>
  );
}
