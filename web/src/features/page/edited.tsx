import { useEffect, useState } from "react";

import { timestamp } from "@/api/boundary";
import type { PageNode, Timestamp } from "@/api/types";
import { lastEditedBy, preparePageHistory } from "@/features/history";
import { brieflyFromNow } from "@/lib/from-now";
import { useMediaQuery } from "@/lib/useMediaQuery";
import { Popover, Tooltip, VisuallyHidden } from "@/ui";

/**
 * Below this width the top bar has no room for when the page was edited: the head of the page
 * says it then, under the title. The same width from which the breadcrumbs show more than one step.
 */
export const NO_ROOM_QUERY = "(width < 1000px)";

/** How often the distance from now is counted anew, so that "just now" does not stay for an hour. */
const TICK_MS = 30_000;

const moments = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });

/** The clock, in the server's form, at most half a minute behind. */
function useNow(): Timestamp {
  const [now, setNow] = useState(() => timestamp(new Date()));
  useEffect(() => {
    const timer = setInterval(() => setNow(timestamp(new Date())), TICK_MS);
    return () => clearInterval(timer);
  }, []);
  return now;
}

/** Exactly when the page was last edited: "3 Dec 2026, 14:02". */
export const editedMoment = ({ updated_at }: PageNode): string =>
  moments.format(new Date(updated_at));

/**
 * Who last edited the page, through what if a program did it, and exactly when: "Last edited by
 * Ana through Claude, 3 Dec 2026, 14:02".
 */
export const editedSentence = (node: PageNode): string =>
  `${lastEditedBy(node.edited_by)}, ${editedMoment(node)}`;

const line =
  "flex h-control shrink-0 items-center rounded-sm px-1.5 text-xs whitespace-nowrap text-ink-faint hover:bg-hover hover:text-ink";

export interface EditedProps {
  node: PageNode;
  /** Opens the history of the page, for somebody who may edit it. A reader has none to open. */
  onHistory: (() => void) | null;
}

/**
 * When the page was last edited, in the top bar: "Edited 5m ago", "Edited 3 Dec". Pointing at it
 * or focusing it says by whom and exactly when, and through what if a program did it. Pressing it
 * opens the history for somebody who may edit the page, and says the same for a reader.
 */
export function Edited({ node, onHistory }: EditedProps) {
  const now = useNow();
  const hasRoom = !useMediaQuery(NO_ROOM_QUERY);
  if (!hasRoom) return null;
  const sentence = editedSentence(node);
  const words = (
    <>
      Edited&nbsp;
      <time dateTime={node.updated_at}>{brieflyFromNow(node.updated_at, now)}</time>
    </>
  );
  if (onHistory === null) {
    return (
      <Tooltip content={sentence}>
        <Popover
          aria-label="When this page was last edited"
          align="end"
          trigger={
            <button type="button" className={line}>
              {words}
            </button>
          }
        >
          <p className="max-w-64 text-sm text-pretty text-ink">{sentence}</p>
        </Popover>
      </Tooltip>
    );
  }
  return (
    <Tooltip content={sentence}>
      <button
        type="button"
        className={line}
        onClick={onHistory}
        onMouseEnter={preparePageHistory}
        onFocus={preparePageHistory}
      >
        {words}
        <VisuallyHidden>. {sentence}. Opens the version history.</VisuallyHidden>
      </button>
    </Tooltip>
  );
}
