import { useInfiniteQuery } from "@tanstack/react-query";
import { useCallback, useEffect, useRef, useState } from "react";

import { nameOf } from "@/api/comment-words";
import { joined } from "@/api/list";
import type { Comment, Thread, ThreadId, UserId } from "@/api/types";

import { threadsQuery, type Threads, type Where } from "./queries";

/** The open threads as they were read, part by part. */
type Listed = Pick<Threads, "pages">;

/**
 * What a screen reader is told about the comments, in one polite region: what the person did once
 * it is done, and what others wrote meanwhile. The same words twice in a row are two things to
 * say, so a space that nobody hears tells the second from the first.
 */
export function useSaid(): [string, (words: string) => void] {
  const [said, setSaid] = useState({ words: "", turn: 0 });
  const announce = useCallback((words: string) => {
    setSaid((was) => ({ words, turn: was.turn + 1 }));
  }, []);
  return [said.turn % 2 === 0 ? said.words : `${said.words}\u00A0`, announce];
}

/**
 * What was among the open threads since the page was opened. A thread stays in mind when it
 * leaves the list, so that one which is reopened is not taken for a new one.
 */
interface Seen {
  /** How many parts of the list were read: one more brings threads that are new only here. */
  parts: number;
  /** When the newest comment was written, as the server says. */
  newest: number;
  answers: ReadonlyMap<ThreadId, number>;
}

const NOTHING: Seen = { parts: 0, newest: 0, answers: new Map() };

const latestOf = (thread: Thread): Comment => thread.last ?? thread.first;

const threadsOf = (list: Listed): Thread[] => joined(list);

function seenIn(list: Listed, was: Seen): Seen {
  const threads = threadsOf(list);
  const times = threads.map((thread) => Date.parse(latestOf(thread).created_at));
  return {
    parts: list.pages.length,
    newest: Math.max(was.newest, ...times),
    answers: new Map([...was.answers, ...threads.map(({ id, replies }) => [id, replies] as const)]),
  };
}

/**
 * "Ben answered" or "Ben commented", if the list has a comment that is newer than all that were
 * there before, in a thread that has grown or begun, and that this person did not write.
 */
function newsIn(list: Listed, was: Seen, me: UserId): string | null {
  for (const thread of threadsOf(list)) {
    const comment = latestOf(thread);
    const before = was.answers.get(thread.id);
    const hasGrown = before === undefined ? thread.replies === 0 : thread.replies > before;
    const isMine = comment.by.kind === "person" && comment.by.person.user_id === me;
    if (hasGrown && !isMine && Date.parse(comment.created_at) > was.newest) {
      return `${nameOf(comment.by)} ${before === undefined ? "commented" : "answered"}`;
    }
  }
  return null;
}

/** Says what other people write on the page while it is open. */
export function useNews(where: Where, me: UserId, announce: (words: string) => void): void {
  const { data } = useInfiniteQuery(threadsQuery(where, "open"));
  const seen = useRef<Seen | null>(null);
  useEffect(() => {
    if (data === undefined) return;
    const was = seen.current;
    seen.current = seenIn(data, was ?? NOTHING);
    if (was?.parts !== data.pages.length) return;
    const news = newsIn(data, was, me);
    if (news !== null) announce(news);
  }, [data, me, announce]);
}
