import { useInfiniteQuery } from "@tanstack/react-query";
import { useMemo, useState } from "react";

import type { MarkedWords } from "@/editor";
import { Button } from "@/ui";

import { type OnWords, useDesk } from "./desk";
import { LoadFailure } from "./entry";
import { ThreadList } from "./list";
import { LostDrafts } from "./lost";
import { threadsQuery } from "./queries";
import { useReader, type Who } from "./reader";
import { Pale, Write } from "./write";

const PAGE = { at: "page" } as const;

export interface OnPageProps {
  who: Who;
  /** The page is in the trash: its comments are shown, and nothing is written. */
  frozen: boolean;
  /** The line was pressed before this was there: the field is open from the start. */
  writesAtOnce: boolean;
  /** The comment on marked words that was begun last, and whether its field is in the panel now. */
  begun: OnWords;
  isWritten: boolean;
  onGoOn: (words: MarkedWords, draft: string) => void;
}

/**
 * Under the title of a page: the comments that somebody typed and that have no place any more, and
 * the threads about the page as a whole.
 */
export function OnPage({ begun, isWritten, onGoOn, ...props }: OnPageProps) {
  // Nobody writes on a page in the trash, and whoever may do so elsewhere can again once it is back.
  const may = props.frozen ? "trashed" : props.who.writes ? "write" : "no_right";
  return (
    <>
      <LostDrafts may={may} begun={begun} isWritten={isWritten} onGoOn={onGoOn} />
      <Threads {...props} />
    </>
  );
}

/**
 * The open threads about the page as a whole, and the quiet line that begins one. Somebody who may
 * only read gets the threads and a word about it, and with no thread nothing at all.
 */
function Threads({
  who,
  frozen,
  writesAtOnce,
}: Omit<OnPageProps, "begun" | "isWritten" | "onGoOn">) {
  const desk = useDesk();
  const asked = useInfiniteQuery(threadsQuery(desk.where, "open"));
  const named = useMemo(() => asked.data?.pages.map((part) => part.named), [asked.data]);
  const reader = useReader(who, named);
  const threads = useMemo(
    () =>
      (asked.data?.pages ?? [])
        .flatMap((part) => part.items)
        .filter((thread) => thread.anchor.kind === "page"),
    [asked.data],
  );
  const [isWriting, setWriting] = useState(writesAtOnce);
  const sending = desk.sending(PAGE);
  const hasFailed = asked.isError && asked.data === undefined;
  if (threads.length === 0 && !who.writes && !hasFailed) return null;
  return (
    <section aria-label="Comments on this page" className="cm-onpage">
      {hasFailed && (
        <LoadFailure onAgain={() => void asked.refetch()} isAsking={asked.isFetching} />
      )}
      <ThreadList
        label="Threads about this page"
        list="open"
        threads={threads}
        reader={reader}
        frozen={frozen}
      />
      {asked.hasNextPage && (
        <Button
          variant="ghost"
          size="sm"
          loading={asked.isFetchingNextPage}
          onClick={() => void asked.fetchNextPage()}
        >
          Show more comments
        </Button>
      )}
      {sending !== null && <Pale text={sending} reader={reader} />}
      {who.writes ? (
        <Write
          place={PAGE}
          line="Add a comment…"
          label="Add a comment"
          action="Comment"
          reader={reader}
          open={isWriting}
          onOpen={setWriting}
        />
      ) : (
        !frozen && threads.length > 0 && <p className="cm-note">You can read comments here.</p>
      )}
    </section>
  );
}
