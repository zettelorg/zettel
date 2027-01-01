import { useInfiniteQuery } from "@tanstack/react-query";
import { ArrowLeft } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";

import { errorCode } from "@/api/errors";
import type { Thread } from "@/api/types";
import { isFocusFree } from "@/lib/focus-free";
import { Button, Icon } from "@/ui";

import { focusShown } from "@/lib/focus";
import { useDesk } from "./desk";
import { LoadFailure } from "./entry";
import { threadQuery, type WholeThread } from "./queries";
import { useReader, type Who } from "./reader";
import { type Opened, ThreadCard } from "./thread";
import type { PanelView } from "./use-comments";
import { Waiting } from "./waiting";
import { threadName } from "./words";

/** The way back from one thread, or from a comment on marked words, to all of them. */
export function BackToAll({ onAll }: { onAll: () => void }) {
  return (
    <Button
      variant="ghost"
      size="sm"
      className="self-start"
      iconStart={<Icon icon={ArrowLeft} size="sm" />}
      onClick={onAll}
    >
      All comments
    </Button>
  );
}

/** What the server has said of the thread. */
type Found =
  | { is: "asked" }
  | { is: "there"; thread: Thread }
  /** Deleted, or never there. */
  | { is: "gone" }
  | { is: "failed" };

function foundIn({ data, error }: { data: WholeThread | undefined; error: unknown }): Found {
  // Also once it was there: somebody deleted it while it was read.
  if (errorCode(error) === "not_found") return { is: "gone" };
  const thread = data?.pages.at(-1)?.thread;
  if (thread !== undefined) return { is: "there", thread };
  return { is: error === null ? "asked" : "failed" };
}

/** Whether the keyboard is nobody's, or in the panel itself, where a field has just gone. */
const isFree = (place: HTMLElement | null): boolean =>
  isFocusFree() || place?.contains(document.activeElement) === true;

export interface OneProps {
  view: Extract<PanelView, { is: "one" }>;
  who: Who;
  /** The page is in the trash: nothing can be written or changed. */
  frozen: boolean;
  onAll: () => void;
}

/**
 * One thread with all that was said in it, whatever its state is: the one on the words that were
 * pressed, or the one that a link leads to. Whoever came by a link or a key has the focus on it.
 * Whoever pressed its words is still in the text, and a screen reader is told which thread it is.
 */
export function One({ view, who, frozen, onAll }: OneProps) {
  const desk = useDesk();
  const { thread: id, focus } = view;
  const asked = useInfiniteQuery(threadQuery(desk.where, id));
  const named = useMemo(() => asked.data?.pages.map((part) => part.named), [asked.data]);
  const reader = useReader(who, named);
  const [opened, setOpened] = useState<Opened>({ whole: true, answering: false });
  const place = useRef<HTMLDivElement>(null);
  const found = foundIn(asked);
  const thread = found.is === "there" ? found.thread : null;
  const { announce } = desk;
  const name = thread === null ? null : threadName(thread);
  const said = useRef<unknown>(null);
  useEffect(() => {
    // Once for each time that it is asked for, and not when somebody answers in it.
    if (name === null || said.current === view) return;
    said.current = view;
    if (focus === "text") announce(name);
    else if (focus === "thread" || isFree(place.current)) {
      focusShown(place.current?.querySelector("article"));
    }
  }, [view, focus, name, announce]);
  return (
    <div ref={place} className="cm-panel-body">
      <BackToAll onAll={onAll} />
      {thread !== null && (
        <ThreadCard
          thread={thread}
          reader={reader}
          frozen={frozen}
          opened={opened}
          onOpened={(how) => setOpened((now) => ({ ...now, ...how, whole: true }))}
        />
      )}
      {found.is === "asked" && <Waiting />}
      {found.is === "gone" && (
        <p role="status" className="cm-gone">
          This thread was deleted.
        </p>
      )}
      {found.is === "failed" && (
        <LoadFailure onAgain={() => void asked.refetch()} isAsking={asked.isFetching} />
      )}
    </div>
  );
}
