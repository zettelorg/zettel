import { useInfiniteQuery } from "@tanstack/react-query";
import { useLocation } from "@tanstack/react-router";
import { useEffect, useMemo, useState } from "react";

import type { PageNode, ThreadId } from "@/api/types";
import type { Doing, MarkedWords, TextComments, WordsLook } from "@/editor";
import { atLeastLevel } from "@/features/sharing";
import { threadIn } from "@/features/tree";

import { type Threads, threadsQuery, useWhere } from "./queries";
import { Talk } from "./talk";

/**
 * Who gets the keyboard when a thread is shown. `thread`: somebody followed a link or pressed a key to read it.
 * `free`: the thread, unless the person has gone on to something else, because it comes when the server
 * has answered. `text`: they pressed on its words and go on in the text.
 */
export type Focus = "thread" | "free" | "text";

/** What the panel shows: all threads, one of them, or the field for a comment on marked words. */
export type PanelView =
  | { is: "closed" }
  | { is: "all" }
  | { is: "one"; thread: ThreadId; focus: Focus }
  /** `turn` is another number each time that somebody begins, also on the same words. */
  /** `draft`: the words that were typed for it before, or `null` for whichever are kept. */
  | { is: "words"; words: MarkedWords; draft: string | null; turn: number };

export type OpenPanel = Exclude<PanelView, { is: "closed" }>;

const CLOSED: PanelView = { is: "closed" };

/** The comments of the page that is shown: what the panel shows, and what the text knows of them. */
export interface PageCommentsState {
  panel: PanelView;
  show: (panel: PanelView) => void;
  /**
   * The comment of this turn has its thread, which takes the place of its field. If the field is not
   * there any more, the person has closed it or begun another, and nothing is shown to them.
   */
  made: (turn: number, thread: ThreadId) => void;
  /** Opens the field again for a comment on these words that was begun before. */
  goOn: (words: MarkedWords, draft: string) => void;
  /** Opens the panel with all threads, or closes it. */
  toggle: () => void;
  /** What the text of the page is given. */
  text: TextComments;
  talk: Talk;
}

/** What is known of the open threads of the page. */
type Known =
  /** Nothing has been said yet. */
  | { is: "asked" }
  /** The list goes on, or could not be read: a thread that is not in `open` may be open all the same. */
  | { is: "partly"; open: ReadonlySet<ThreadId> }
  | { is: "all"; open: ReadonlySet<ThreadId> };

interface Listed {
  data: Threads | undefined;
  hasNextPage: boolean;
  isError: boolean;
}

function knownOf({ data, hasNextPage, isError }: Listed): Known {
  if (data === undefined) return isError ? { is: "partly", open: new Set() } : { is: "asked" };
  const open = new Set(data.pages.flatMap((part) => part.items.map(({ id }) => id)));
  return { is: hasNextPage ? "partly" : "all", open };
}

/**
 * How the words of a thread look. Only a thread that the server has listed for this person stands
 * out, so the mark of one that is resolved, deleted or of another page is no highlight. While the
 * list is not whole, one that is missing in it does too, and the panel says what became of it.
 */
export function lookFor(thread: ThreadId, known: Known, doing: Doing): WordsLook {
  if (doing.is === "reading" && doing.thread === thread) return "read";
  switch (known.is) {
    case "asked":
      return "quiet";
    case "partly":
      return "open";
    case "all":
      return known.open.has(thread) ? "open" : "quiet";
  }
}

function doingIn(panel: PanelView): Doing {
  switch (panel.is) {
    case "closed":
    case "all":
      return { is: "nothing" };
    case "one":
      return { is: "reading", thread: panel.thread };
    case "words":
      return { is: "writing", words: panel.words };
  }
}

/** Shows the thread that the address names, once for each address that names another one. */
function useLinked(show: (view: PanelView) => void): void {
  const hash = useLocation({ select: (location) => location.hash });
  const [seen, setSeen] = useState("");
  if (hash === seen) return;
  setSeen(hash);
  const thread = threadIn(hash);
  if (thread !== null) show({ is: "one", thread, focus: "thread" });
}

/**
 * Holds together the text of a page, its comments and the address: a press on commented words and
 * a link to a thread open that thread in the panel, and marked words the field for a comment.
 */
export function usePageComments(node: PageNode, trashed: boolean): PageCommentsState {
  const [panel, show] = useState<PanelView>(CLOSED);
  const [{ talk, goOn }] = useState(() => {
    let turn = 0;
    const begin = (words: MarkedWords, draft: string | null) => {
      turn += 1;
      show({ is: "words", words, draft, turn });
    };
    const made = new Talk(node.id, {
      write: (words) => begin(words, null),
      open: (thread, by) => show({ is: "one", thread, focus: by === "key" ? "thread" : "text" }),
    });
    return { talk: made, goOn: begin };
  });
  useLinked(show);
  const where = useWhere(node.id);
  const { data, hasNextPage, isError } = useInfiniteQuery(threadsQuery(where, "open"));
  const known = useMemo(
    () => knownOf({ data, hasNextPage, isError }),
    [data, hasNextPage, isError],
  );
  const doing = useMemo(() => doingIn(panel), [panel]);
  const mayWrite = !trashed && atLeastLevel(node.level, "comment");
  useEffect(() => {
    talk.tell({ mayWrite, doing, lookOf: (thread) => lookFor(thread, known, doing) });
  }, [talk, mayWrite, known, doing]);
  return useMemo(
    () => ({
      panel,
      show,
      made: (turn, thread) =>
        show((now) =>
          now.is === "words" && now.turn === turn ? { is: "one", thread, focus: "free" } : now,
        ),
      toggle: () => show((now) => (now.is === "closed" ? { is: "all" } : CLOSED)),
      goOn,
      text: talk,
      talk,
    }),
    [panel, talk, goOn],
  );
}
