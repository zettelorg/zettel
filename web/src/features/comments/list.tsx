import { useCallback, useEffect, useId, useRef, useState } from "react";

import type { Thread, ThreadId, ThreadState } from "@/api/types";

import { focusShown } from "@/lib/focus";
import type { Reader } from "./reader";
import { CLOSED, Ghost, type Opened, ThreadCard } from "./thread";

/** A thread of the list, or one that left it while it was open here and says so until the next click. */
interface Row {
  thread: Thread;
  gone: boolean;
}

interface Rows {
  /** The answer of the server that these were made of. */
  of: readonly Thread[];
  rows: readonly Row[];
}

const isOpened = (opened: Opened | undefined): boolean =>
  opened !== undefined && (opened.whole || opened.answering);

/**
 * The rows after an answer of the server: its threads, in its order, and between them, where they
 * stood, the threads that it no longer has and that were open here.
 */
function merged(was: readonly Row[], now: readonly Thread[], open: (id: ThreadId) => boolean) {
  const rows: Row[] = now.map((thread) => ({ thread, gone: false }));
  let after = -1;
  for (const { thread, gone } of was) {
    const at = rows.findIndex((row) => !row.gone && row.thread.id === thread.id);
    if (at >= 0) {
      after = at;
    } else if (gone || open(thread.id)) {
      after += 1;
      rows.splice(after, 0, { thread, gone: true });
    }
  }
  return rows;
}

const STEPS: Readonly<Record<string, number>> = { ArrowDown: 1, ArrowUp: -1 };

/** Where the arrow keys and Enter belong to what is typed or chosen, and not to the list: a menu opens with them. */
const TAKES_KEYS =
  "input, textarea, select, [contenteditable='true'], [role='menu'], [aria-haspopup='menu']";

/**
 * Up and Down move between the threads of a list, from anywhere in it but a field, and Enter on a
 * thread opens it. The buttons of a thread are reached with Tab, as everywhere.
 */
function threadKey(event: KeyboardEvent, list: HTMLElement, open: (id: string) => void): void {
  const { target } = event;
  if (!(target instanceof HTMLElement) || target.closest(TAKES_KEYS) !== null) return;
  const here = target.closest<HTMLElement>("article[data-thread]");
  if (event.key === "Enter") {
    if (here !== target) return;
    event.preventDefault();
    open(here.getAttribute("data-thread") ?? "");
    return;
  }
  const step = STEPS[event.key];
  if (step === undefined) return;
  const all = [...list.querySelectorAll<HTMLElement>("article[data-thread]")];
  const next = all[here === null ? 0 : all.indexOf(here) + step];
  if (next === undefined) return;
  event.preventDefault();
  focusShown(next);
}

/** Listens for those keys on the list for as long as it is there. */
function useThreadKeys(open: (id: string) => void) {
  const latest = useRef(open);
  useEffect(() => {
    latest.current = open;
  });
  return useCallback((list: HTMLElement | null) => {
    if (list === null) return undefined;
    const onKey = (event: KeyboardEvent) => threadKey(event, list, (id) => latest.current(id));
    list.addEventListener("keydown", onKey);
    return () => list.removeEventListener("keydown", onKey);
  }, []);
}

/** Takes the threads that are gone out of the list at the next click, or with Escape. */
function useLetGo(isHolding: boolean, letGo: () => void): void {
  const latest = useRef(letGo);
  useEffect(() => {
    latest.current = letGo;
  });
  useEffect(() => {
    if (!isHolding) return undefined;
    const go = () => latest.current();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") go();
    };
    document.addEventListener("click", go);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("click", go);
      document.removeEventListener("keydown", onKey);
    };
  }, [isHolding]);
}

export interface ThreadListProps {
  /** What the list is called: "Open threads". */
  label: string;
  /** What stands above it while it has a thread, for a group among others. */
  heading?: string;
  /** The state of the threads in it. One that changes its state leaves the list. */
  list: ThreadState;
  threads: readonly Thread[];
  reader: Reader;
  /** The page is in the trash: nothing can be written or changed. */
  frozen: boolean;
}

/**
 * Threads, one under the other. A thread that somebody else resolves or deletes while it is open
 * here is not just gone: in its place stands what became of it, until the next click. So a list is
 * drawn also where no thread is expected: it draws nothing while it has none.
 */
export function ThreadList({ label, heading, list, threads, reader, frozen }: ThreadListProps) {
  const headingId = useId();
  const [opened, setOpened] = useState<ReadonlyMap<ThreadId, Opened>>(new Map());
  const [shown, setShown] = useState<Rows>(() => ({
    of: threads,
    rows: threads.map((thread) => ({ thread, gone: false })),
  }));
  if (shown.of !== threads) {
    const rows = merged(shown.rows, threads, (id) => isOpened(opened.get(id)));
    setShown({ of: threads, rows });
  }
  // What it does not say stays as it is by then: an answer may arrive long after it was sent.
  const open = (thread: ThreadId, how: Partial<Opened>) => {
    setOpened((now) => new Map(now).set(thread, { ...(now.get(thread) ?? CLOSED), ...how }));
  };
  useLetGo(
    shown.rows.some(({ gone }) => gone),
    () => {
      const left = new Set(shown.rows.flatMap(({ thread, gone }) => (gone ? [thread.id] : [])));
      setShown({ of: shown.of, rows: shown.rows.filter(({ gone }) => !gone) });
      setOpened((now) => new Map([...now].filter(([id]) => !left.has(id))));
    },
  );
  const keys = useThreadKeys((id) => {
    const thread = threads.find((one) => one.id === id);
    if (thread === undefined) return;
    const mayAnswer = reader.writes && !frozen && thread.status.state === "open";
    open(thread.id, { whole: true, answering: mayAnswer });
  });
  if (shown.rows.length === 0) return null;
  const rows = (
    <div ref={keys} role="list" aria-label={label} className="cm-list">
      {shown.rows.map(({ thread, gone }) => (
        <div key={thread.id} role="listitem">
          {gone ? (
            <Ghost thread={thread} list={list} />
          ) : (
            <ThreadCard
              thread={thread}
              reader={reader}
              frozen={frozen}
              opened={opened.get(thread.id) ?? CLOSED}
              onOpened={(how) => open(thread.id, how)}
            />
          )}
        </div>
      ))}
    </div>
  );
  if (heading === undefined) return rows;
  return (
    <section aria-labelledby={headingId} className="cm-group">
      <h3 id={headingId} className="cm-group-name">
        {heading}
      </h3>
      {rows}
    </section>
  );
}
