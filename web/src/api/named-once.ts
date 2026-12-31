import { dropDraft, keepDraft, keptDraft, partOf } from "@/lib/drafts";
import { holdLock, type PageLock } from "@/lib/page-lock";
import { PATIENCE } from "@/lib/patience";

import { newChangeKey, parseId } from "./boundary";
import { ApiError, DoneBefore, errorCode } from "./errors";
import { wasRefused } from "./outcome";
import type { ChangeKey } from "./types";

/**
 * Something that is made with a request is made once, also when the person sends it again.
 *
 * The answer to a change can get lost: the thing is made, and the words are still in the field.
 * Whoever presses the button again means the same thing, so the request goes out under the same name
 * (`Change-Key`), and the server makes nothing twice. A name stands for one request exactly: any
 * other text, or another place, is another thing and gets a name of its own.
 *
 * The names are kept with the drafts, from before the request is sent until its outcome is known. So
 * a reload in between, after which the words of a draft are there again, doubles nothing either.
 *
 * How sure that is wears off. Somebody who sends the same words at once has seen no answer, and gets
 * the thing as if nothing had happened. Hours later it can be something else that they want to say in
 * the same words: "Done." in a thread, a second "Meeting" in the same place. Then they are told that it
 * was done before, with the words still where they typed them, and the next try makes a new one.
 *
 * Only for what is made. A change that sets something is another matter: "A" that got no answer, then "B",
 * then "A" again would be answered as done, and "B" would stay.
 */

/** As long as the server knows a name. After that the same request is a new one there too. */
const KNOWN_MS = 24 * 60 * 60 * 1000;
/** For so long after it was sent first, the same request is taken for the same wish without a word. */
export const SURE_MS = 2 * 60 * 1000;
/** Of more than these the oldest is forgotten. */
const MOST = 20;

/** A request that was sent and whose outcome nobody has heard. */
interface Unanswered {
  /** What was asked for, letter by letter: the route, its address and its body. */
  what: string;
  key: ChangeKey;
  /** When it was first sent, in milliseconds. */
  at: number;
  /**
   * The last moment at which a page may still wait for the answer, in milliseconds, or `NOBODY`: also
   * for a page that says with a lock that it waits. The page that sent it writes that down, and no name
   * of the page: a tab that was duplicated has all that the first one has, so nothing kept in a tab
   * tells the two apart.
   */
  waitsUntil: number;
}

/** No note says that a page waits for the answer: that moment is long past, wherever the clock is set to. */
const NOBODY = 0;

/** How sure it is that a request which the server has done before is the same wish. */
export type Wish = "the_same" | "maybe_another";

/** How a request is sent: under which name, and what it means if the server knows that name. */
export interface Named {
  changeKey: ChangeKey;
  wish: Wish;
}

const NAME = "unanswered-changes";

/** Requests of this page that are on their way: the same thing asked for meanwhile is a second one. */
const flying = new Set<ChangeKey>();

function read(entry: unknown): Unanswered[] {
  const [what, raw, at] = [partOf(entry, "what"), partOf(entry, "key"), partOf(entry, "at")];
  const key = parseId("ChangeKey", typeof raw === "string" ? raw : undefined);
  const waitsUntil = partOf(entry, "waitsUntil");
  if (typeof what !== "string" || typeof at !== "number" || key === null) return [];
  if (typeof waitsUntil !== "number") return [];
  return Date.now() - at < KNOWN_MS ? [{ what, key, at, waitsUntil }] : [];
}

function unanswered(): Unanswered[] {
  const kept = keptDraft(NAME);
  return Array.isArray(kept) ? kept.flatMap(read) : [];
}

function keep(all: readonly Unanswered[]): void {
  if (all.length === 0) dropDraft(NAME);
  else keepDraft(NAME, all.slice(-MOST));
}

function forget(key: ChangeKey): void {
  const all = unanswered();
  if (all.some((one) => one.key === key)) keep(all.filter((one) => one.key !== key));
}

/** Notes until when a page may wait for the answer to a request, if that is still unanswered. */
function waits(key: ChangeKey, waitsUntil: number): void {
  const all = unanswered();
  if (all.some((one) => one.key === key))
    keep(all.map((one) => (one.key === key ? { ...one, waitsUntil } : one)));
}

/** What the server says before it has looked whether the change was made by an earlier request. */
const unlooked: ReadonlySet<string | null> = new Set(["rate_limited", "unauthenticated"]);

/**
 * Whether a failure says what became of the change. A refusal does: the server looks first whether
 * it has made the change under that name. For one that was sent before, a refusal to look at all
 * says nothing about the first time.
 */
function settles(error: unknown, isSecond: boolean): boolean {
  if (error instanceof DoneBefore) return true;
  if (error instanceof ApiError && error.code === "already_done") return true;
  return wasRefused(error) && !(isSecond && unlooked.has(errorCode(error)));
}

/**
 * How this page tells every other one that it waits for the answer to a request. Where the browser has
 * locks, it holds one of the name of the request, and a page that died waits for nothing from that
 * moment on. Elsewhere it is the note, and a page that died has not taken it back: until the time of
 * its request is up, the same request is another thing. It may be made twice then, which people see
 * and can undo; taken for the first one it would not be made at all.
 */
interface Waiting {
  /** What the note says while this page waits. */
  waitsUntil: number;
  begin: () => void;
  end: () => void;
}

function byNote(key: ChangeKey): Waiting {
  const waitsUntil = Date.now() + PATIENCE;
  return {
    waitsUntil,
    begin: () => waits(key, waitsUntil),
    end: () => waits(key, NOBODY),
  };
}

const LOCK = "zettel-unanswered:";

function byLock(key: ChangeKey, held: PageLock): Waiting {
  let lock: PageLock | null = held;
  return {
    waitsUntil: NOBODY,
    begin: () => {
      lock ??= holdLock(LOCK + key, "wait");
    },
    end: () => {
      lock?.release();
      lock = null;
    },
  };
}

/** Whether no note says that a page waits for the answer to this request, and this page does not. */
const isOver = ({ key, waitsUntil }: Unanswered): boolean =>
  !flying.has(key) && Date.now() > waitsUntil;

/** The names of the same request from before for which nobody waits, as far as a note can say. */
const overBefore = (what: string): ChangeKey[] =>
  unanswered().flatMap((one) => (one.what === what && isOver(one) ? [one.key] : []));

/** The name that a request goes out under, and how this page says that it waits for the answer. */
interface TakenUp {
  key: ChangeKey;
  waiting: Waiting;
}

/**
 * Takes up the name of the same request from before if nobody waits under it, or else a new one.
 * Whoever gets the lock of a name is the only one that waits under it, so of two pages that send the
 * same request at once only one takes up the name from before.
 */
async function takeUp(what: string): Promise<TakenUp> {
  const before = overBefore(what);
  for (;;) {
    const again = before.shift();
    const key = again ?? newChangeKey();
    const lock = holdLock(LOCK + key, "leave");
    const given = await lock.given;
    // The answer to the one from before may have come meanwhile.
    if (given !== "taken" && (again === undefined || overBefore(what).includes(key))) {
      flying.add(key);
      return { key, waiting: given === "held" ? byLock(key, lock) : byNote(key) };
    }
    lock.release();
  }
}

/** Sends a request that makes something, under the name that the same request had if it got no answer. */
export async function namedOnce<Answer>(
  what: string,
  send: (named: Named) => Promise<Answer>,
): Promise<Answer> {
  const { key, waiting } = await takeUp(what);
  const all = unanswered();
  const before = all.find((one) => one.key === key);
  const sentAt = Date.now();
  const at = before?.at ?? sentAt;
  const { waitsUntil } = waiting;
  keep([...all.filter((one) => one !== before), { what, key, at, waitsUntil }]);
  const answered = new AbortController();
  const { signal } = answered;
  // A page that goes takes its requests along. One that the browser brings back has them still.
  window.addEventListener("pagehide", waiting.end, { signal });
  window.addEventListener("pageshow", waiting.begin, { signal });
  // A clock that was set back since says nothing about how long ago it was.
  const ago = sentAt - at;
  const wish = ago >= 0 && ago < SURE_MS ? "the_same" : "maybe_another";
  try {
    const answer = await send({ changeKey: key, wish });
    forget(key);
    return answer;
  } catch (error) {
    if (settles(error, before !== undefined)) forget(key);
    throw error;
  } finally {
    answered.abort();
    flying.delete(key);
    waiting.end();
  }
}
