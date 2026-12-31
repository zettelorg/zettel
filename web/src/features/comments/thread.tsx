import { useInfiniteQuery } from "@tanstack/react-query";
import { Check } from "lucide-react";
import { useMemo, useState } from "react";

import { errorCode } from "@/api/errors";
import { joined } from "@/api/list";
import type { Thread, ThreadState } from "@/api/types";
import { Confirm, When } from "@/features/settings";
import { Button, IconButton, MenuItem, Skeleton } from "@/ui";

import { CommentRow } from "./comment";
import { type Act, useDesk } from "./desk";
import { LoadFailure } from "./entry";
import { More } from "./more";
import { threadQuery } from "./queries";
import { type Reader, useReader } from "./reader";
import { aboutWords, threadName } from "./words";
import { Pale, Write } from "./write";

/** How far a thread is opened here: with all that was said in it, and with the field for an answer. */
export interface Opened {
  whole: boolean;
  answering: boolean;
}

export const CLOSED: Opened = { whole: false, answering: false };

/** From so many answers on, a thread shows its first comment, how many more there are, and its last. */
const FOLDED_FROM = 2;

interface PartProps {
  thread: Thread;
  reader: Reader;
  frozen: boolean;
}

/**
 * What a thread is about, unless that is the page: the words that were marked, in grey. While they
 * are in the text, a press on them leads there.
 */
function About({ thread, reader }: Pick<PartProps, "thread" | "reader">) {
  const { anchor, id } = thread;
  const about = aboutWords(anchor);
  if (about === null) return null;
  const { goToWords } = reader;
  const quote = about.quote === null ? null : <bdi>{about.quote}</bdi>;
  if (anchor.kind === "text" && goToWords !== null) {
    return (
      <button
        type="button"
        className="cm-about"
        title="Show in the text"
        onClick={() => goToWords(id)}
      >
        {about.lead} {quote}
      </button>
    );
  }
  return (
    <p className="cm-about">
      {about.lead} {quote}
    </p>
  );
}

/** "Resolved by Ben · 1 h", and the way back for whoever may write. */
function Resolved({ thread, reader, frozen }: PartProps) {
  const desk = useDesk();
  const { status } = thread;
  if (status.state !== "resolved") return null;
  return (
    <p className="cm-resolved">
      <span>
        Resolved
        {status.by !== null && (
          <>
            {" by "}
            <bdi>{status.by.display_name}</bdi>
          </>
        )}
        {" · "}
        <When at={status.at} form="relative" />
      </span>
      {reader.writes && !frozen && (
        <Button
          variant="ghost"
          size="sm"
          disabled={desk.isBusy(thread.id)}
          onClick={() => desk.act({ act: "reopen", thread: thread.id })}
        >
          Reopen
        </Button>
      )}
    </p>
  );
}

interface HeadProps extends PartProps {
  /** Something is done to the thread that takes it out of its list: it is open here no longer. */
  onLeave: () => void;
}

/** What is done to a thread as a whole, beside its first comment: resolve it, or delete it. */
function useHead({ thread, reader, frozen, onLeave }: HeadProps) {
  const desk = useDesk();
  const [asking, setAsking] = useState(false);
  const remove: Act = { act: "delete", thread: thread.id };
  const may = !frozen && reader.writes && thread.status.state === "open";
  return {
    lead: may ? (
      <IconButton
        size="sm"
        icon={Check}
        label="Resolve"
        disabled={desk.isBusy(thread.id)}
        onClick={() => {
          onLeave();
          desk.act({ act: "resolve", thread: thread.id });
        }}
      />
    ) : null,
    more: frozen ? null : (
      <>
        <MenuItem onClick={() => reader.copyLink(thread.id)}>Copy link</MenuItem>
        {reader.rules && (
          <MenuItem tone="danger" onClick={() => setAsking(true)}>
            Delete thread…
          </MenuItem>
        )}
      </>
    ),
    dialog: asking && (
      <Confirm
        change={{
          confirmed: (act: Act) => {
            onLeave();
            return desk.acts.confirmed(act);
          },
          explain: desk.acts.explain,
        }}
        input={remove}
        onClose={() => setAsking(false)}
        title="Delete this thread?"
        description="All of its comments are gone for everybody, and cannot be brought back."
        confirmLabel="Delete"
        tone="danger"
      />
    ),
  };
}

interface FoldedProps extends PartProps {
  onWhole: () => void;
}

/** The comments after the first, as the list of threads knows them: how many more, and the last. */
function Folded({ thread, reader, frozen, onWhole }: FoldedProps) {
  const between = thread.replies - 1;
  return (
    <>
      {between > 0 && (
        <button type="button" className="cm-more" onClick={onWhole}>
          {between} more
        </button>
      )}
      {thread.last !== null && (
        // By its comment: a question or a field that is open here is about this one, and goes with it.
        <CommentRow
          key={thread.last.id}
          thread={thread.id}
          comment={thread.last}
          reader={reader}
          frozen={frozen}
        />
      )}
    </>
  );
}

/** The comments after the first, all of them, as the thread itself says. */
function Whole({ thread, reader: listed, frozen }: PartProps) {
  const { where } = useDesk();
  const asked = useInfiniteQuery(threadQuery(where, thread.id));
  const named = useMemo(
    () => [...listed.named, ...(asked.data?.pages.map((part) => part.named) ?? [])],
    [listed.named, asked.data],
  );
  const reader = useReader(listed, named);
  if (asked.data === undefined) {
    // Until it has answered, or if it cannot: what the list knows of the thread.
    const again = () => void asked.refetch();
    return (
      <>
        <Folded thread={thread} reader={listed} frozen={frozen} onWhole={again} />
        {asked.isError && <LoadFailure onAgain={again} isAsking={asked.isFetching} />}
      </>
    );
  }
  const comments = joined(asked.data);
  return (
    <>
      {comments
        .filter(({ id }) => id !== thread.first.id)
        .map((comment) => (
          <CommentRow
            key={comment.id}
            thread={thread.id}
            comment={comment}
            reader={reader}
            frozen={frozen}
          />
        ))}
      <More asked={asked}>Show more</More>
    </>
  );
}

interface FootProps extends PartProps {
  answering: boolean;
  onAnswering: (answering: boolean) => void;
}

/** Under the comments: the answer that is on its way, and the line that becomes the field for one. */
function Foot({ thread, reader, frozen, answering, onAnswering }: FootProps) {
  const desk = useDesk();
  const place = { at: "thread", thread: thread.id } as const;
  const sending = desk.sending(place);
  if (frozen || !reader.writes) return null;
  if (thread.status.state === "resolved")
    return (
      <p className="cm-line" data-off="">
        Reopen to answer
      </p>
    );
  return (
    <>
      {sending !== null && <Pale text={sending} reader={reader} />}
      <Write
        place={place}
        line="Answer…"
        label="Answer"
        action="Answer"
        reader={reader}
        open={answering}
        onOpen={onAnswering}
      />
    </>
  );
}

export interface ThreadCardProps extends PartProps {
  opened: Opened;
  /** What of that is another way now. */
  onOpened: (how: Partial<Opened>) => void;
}

/**
 * One thread: what it is about, what was said in it and by whom, and what its reader may do. A
 * thread with more than its first and its last comment shows how many are between them, and all of
 * them once it is opened.
 */
export function ThreadCard({ thread, reader, frozen, opened, onOpened }: ThreadCardProps) {
  const desk = useDesk();
  const head = useHead({ thread, reader, frozen, onLeave: () => onOpened(CLOSED) });
  const failure = desk.failure(thread.id);
  const isWhole = opened.whole && thread.replies >= FOLDED_FROM;
  return (
    <article
      className="cm-thread"
      aria-label={threadName(thread)}
      tabIndex={-1}
      data-thread={thread.id}
      data-pale={desk.isBusy(thread.id) ? "" : undefined}
    >
      <About thread={thread} reader={reader} />
      <Resolved thread={thread} reader={reader} frozen={frozen} />
      {failure !== null && (
        <p role="alert" className="cm-failure">
          {failure}
        </p>
      )}
      <CommentRow
        key={thread.first.id}
        thread={thread.id}
        comment={thread.first}
        reader={reader}
        frozen={frozen}
        lead={head.lead}
        more={head.more}
      />
      {isWhole ? (
        <Whole thread={thread} reader={reader} frozen={frozen} />
      ) : (
        <Folded
          thread={thread}
          reader={reader}
          frozen={frozen}
          onWhole={() => onOpened({ whole: true })}
        />
      )}
      <Foot
        thread={thread}
        reader={reader}
        frozen={frozen}
        answering={opened.answering}
        onAnswering={(answering) => onOpened({ answering })}
      />
      {head.dialog}
    </article>
  );
}

const ELSEWHERE = "This thread is no longer in this list";

/** What became of a thread that left its list while it was open here. `null` while nobody knows. */
function goneWords(
  { isError, error }: { isError: boolean; error: unknown },
  now: ThreadState | undefined,
  list: ThreadState,
): string | null {
  if (isError) {
    return errorCode(error) === "not_found" ? "This thread was deleted" : ELSEWHERE;
  }
  if (now === undefined) return null;
  // Its state is the same: it went to another group, or to a part that was not read yet.
  if (now === list) return ELSEWHERE;
  return now === "resolved" ? "This thread was resolved" : "This thread was reopened";
}

export interface GhostProps {
  thread: Thread;
  /** The list that it left. */
  list: ThreadState;
}

/**
 * In place of a thread that somebody else took out of the list while it was open here: it says
 * what became of it, so that whoever was reading or answering does not find it gone without a
 * word. Its list takes it away at the next click.
 */
export function Ghost({ thread, list }: GhostProps) {
  const { where } = useDesk();
  const asked = useInfiniteQuery(threadQuery(where, thread.id));
  const now = asked.isFetching ? undefined : asked.data?.pages[0]?.thread.status.state;
  const words = goneWords(asked, now, list);
  return (
    <article className="cm-thread" data-gone="" aria-label={threadName(thread)} tabIndex={-1}>
      {words === null ? (
        <Skeleton shape="block" className="cm-skel" />
      ) : (
        <p role="status" className="cm-gone">
          {words}
        </p>
      )}
    </article>
  );
}
