import { screen, within } from "@testing-library/react";

import type {
  ApiErrorCode,
  Comment,
  CommentAuthor,
  Inline,
  NamedInComments,
  PageNode,
  Person,
  Thread,
  ThreadAnchor,
  ThreadId,
  ThreadStatus,
} from "@/api/types";
import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { testId, testTime } from "@/test/ids";
import { listOf } from "@/test/lists";
import { aNode } from "@/test/pages";
import { addressOf, openApp, W } from "@/test/workspace";

export const P = `${W}/pages/{page_id}`;
export const T = `${P}/threads/{thread_id}`;

export const ana: Person = { user_id: testId("UserId", 1), display_name: "Ana" };
export const ben: Person = { user_id: testId("UserId", 2), display_name: "Ben" };

/** The page that the tests of comments are about, for somebody who may comment and not edit. */
export const plan = aNode(7, { title: "Plan", level: "comment" });

/** The page as a reader of `level` has it. */
export const planFor = (level: PageNode["level"]): PageNode => ({ ...plan, level });

export const plain = (text: string): Inline => ({ type: "text", text, marks: [] });

const by = (person: Person): CommentAuthor => ({ kind: "person", person, through: null });

/** The words of a comment as the server answers with them. The app shows the pieces, and Markdown is for programs. */
export const saying = (text: Inline[]): Comment["said"] => ({
  kind: "text",
  text,
  markdown: text.map((piece) => (piece.type === "text" ? piece.text : "")).join(""),
});

/** Comment `n`, written at minute `n` of an hour long ago. */
export function aComment(n: number, person: Person, text: string | Inline[]): Comment {
  return {
    id: testId("CommentId", n),
    by: by(person),
    said: saying(typeof text === "string" ? [plain(text)] : text),
    created_at: testTime(`2026-12-01T09:${String(n).padStart(2, "0")}:00Z`),
    edited_at: null,
  };
}

/** A thread as the server keeps it: what it is about, its state, and all that was said in it. */
export interface Kept {
  id: ThreadId;
  anchor: ThreadAnchor;
  status: ThreadStatus;
  comments: Comment[];
}

/** Thread `n` about the page, open, with these comments. */
export function aThread(n: number, comments: Comment[], changes: Partial<Kept> = {}): Kept {
  return {
    id: testId("ThreadId", n),
    anchor: { kind: "page" },
    status: { state: "open" },
    comments,
    ...changes,
  };
}

const resolvedBy = (person: Person): ThreadStatus => ({
  state: "resolved",
  by: person,
  at: testTime("2026-12-02T09:00:00Z"),
});

/**
 * A server that keeps the threads of the page as the real one does: a list answers with the first
 * and the last comment of each thread, a thread goes with its last comment, a resolved thread
 * takes no answer, and whoever is signed in is Ana. A test can hold back its answers to what is
 * written, have it refuse that, or have it fail to give the threads.
 */
export function threadServer(kept: readonly Kept[] = [], people: readonly Person[] = [ana, ben]) {
  const store: Store = {
    all: new Map(kept.map((thread) => [thread.id, thread])),
    made: 100,
    held: null,
    refusal: null,
    isDown: false,
    part: null,
    named: { people: [...people], pages: [] },
  };
  const { all } = store;
  return {
    handlers: {
      ...reads(store),
      ...sends(store),
      ...threadChanges(store),
      ...commentChanges(store),
    },
    /** The threads as the server has them now. */
    kept: () => [...all.values()],
    /** What is written from now on is answered when this settles. */
    hold: (until: Promise<void>) => {
      store.held = until;
    },
    /** What is written from now on is refused. */
    refuse: (code: ApiErrorCode) => {
      store.refusal = code;
    },
    /** Whether the threads can be read. */
    down: (down: boolean) => {
      store.isDown = down;
    },
    /** A list is answered in parts of so many from now on, as the real one is when it is long. */
    inParts: (of: number) => {
      store.part = of;
    },
    /** Somebody else answers in a thread, resolves it, deletes it or starts one. */
    answer: (thread: Kept, comment: Comment) => all.get(thread.id)?.comments.push(comment),
    resolve: (thread: Kept, person: Person) => {
      const one = all.get(thread.id);
      if (one !== undefined) one.status = resolvedBy(person);
    },
    drop: (thread: Kept) => all.delete(thread.id),
    start: (thread: Kept) => all.set(thread.id, thread),
  };
}

/** What that server holds. */
interface Store {
  all: Map<ThreadId, Kept>;
  /** The number of what was made last. */
  made: number;
  held: Promise<void> | null;
  refusal: ApiErrorCode | null;
  isDown: boolean;
  /** How many threads or comments one answer has at most; `null` for all of them. */
  part: number | null;
  named: NamedInComments;
}

function shown({ id, anchor, status, comments }: Kept): Thread {
  const [first, ...answers] = comments;
  if (first === undefined) throw new Error("a thread has a comment");
  return {
    id,
    page_id: plan.id,
    anchor,
    status,
    first,
    replies: answers.length,
    last: answers.at(-1) ?? null,
  };
}

function written(store: Store, text: Inline[]): Comment {
  store.made += 1;
  return { ...aComment(store.made % 60, ana, text), id: testId("CommentId", store.made) };
}

/** The part of a list that follows `after`, and where the one after it begins. */
function partOf<Item extends { id: string }>(
  all: readonly Item[],
  after: string | undefined,
  size: number | null,
): { part: Item[]; next: Item["id"] | null } {
  const from = after === undefined ? 0 : all.findIndex(({ id }) => id === after) + 1;
  const part = all.slice(from, from + (size ?? all.length));
  const isLast = from + part.length >= all.length;
  return { part, next: isLast ? null : (part.at(-1)?.id ?? null) };
}

const reads = (store: Store): MockHandlers => ({
  [`GET ${P}/threads`]: ({ query }) => {
    if (store.isDown) return apiFailure("internal");
    const state = query["state"] ?? "open";
    const inState = [...store.all.values()].filter(({ status }) => status.state === state);
    const { part, next } = partOf(inState, query["after"], store.part);
    const open = [...store.all.values()].filter(({ status }) => status.state === "open");
    return { open_threads: open.length, items: part.map(shown), next, named: store.named };
  },
  [`GET ${T}`]: ({ path, query }) => {
    if (store.isDown) return apiFailure("internal");
    const thread = store.all.get(path.thread_id);
    if (thread === undefined) return apiFailure("not_found");
    const { part, next } = partOf(thread.comments, query["after"], store.part);
    return { thread: shown(thread), items: part, next, named: store.named };
  },
});

/** What the server answers to a change, unless it is held back or refused. */
async function unlessRefused<Answer>(store: Store, change: () => Answer) {
  await store.held;
  return store.refusal === null ? change() : apiFailure(store.refusal);
}

const sends = (store: Store): MockHandlers => ({
  [`POST ${P}/threads`]: ({ body }) =>
    unlessRefused(store, () => {
      const thread = aThread(store.made + 1, [written(store, body.text ?? [])]);
      store.all.set(thread.id, thread);
      return shown(thread);
    }),
  [`POST ${T}/comments`]: ({ path, body }) =>
    unlessRefused(store, () => {
      const thread = store.all.get(path.thread_id);
      if (thread === undefined) return apiFailure("not_found");
      if (thread.status.state === "resolved") return apiFailure("conflict");
      const comment = written(store, body.text ?? []);
      thread.comments.push(comment);
      return comment;
    }),
});

const threadChanges = (store: Store): MockHandlers => ({
  [`PUT ${T}/state`]: ({ path, body }) =>
    unlessRefused(store, () => {
      const thread = store.all.get(path.thread_id);
      if (thread === undefined) return apiFailure("not_found");
      thread.status = body.state === "resolved" ? resolvedBy(ana) : { state: "open" };
      return shown(thread);
    }),
  [`DELETE ${T}`]: ({ path }) =>
    unlessRefused(store, () => {
      return store.all.delete(path.thread_id) ? null : apiFailure("not_found");
    }),
});

const commentChanges = (store: Store): MockHandlers => ({
  [`PUT ${T}/comments/{comment_id}`]: ({ path, body }) =>
    unlessRefused(store, () => {
      const thread = store.all.get(path.thread_id);
      const at = thread?.comments.findIndex(({ id }) => id === path.comment_id) ?? -1;
      const was = thread?.comments[at];
      if (thread === undefined || was === undefined) return apiFailure("not_found");
      const now: Comment = {
        ...was,
        said: saying(body.text ?? []),
        edited_at: testTime("2026-12-03T09:00:00Z"),
      };
      thread.comments[at] = now;
      return { comment: now, was: was.said };
    }),
  [`DELETE ${T}/comments/{comment_id}`]: ({ path }) =>
    unlessRefused(store, () => {
      const thread = store.all.get(path.thread_id);
      if (thread === undefined) return apiFailure("not_found");
      thread.comments = thread.comments.filter(({ id }) => id !== path.comment_id);
      if (thread.comments.length === 0) store.all.delete(thread.id);
      return null;
    }),
});

export type ThreadServer = ReturnType<typeof threadServer>;

/** Opens the page on a server with these threads, as Ana, and waits for its title. */
export async function openPlan(
  server: ThreadServer,
  options: Partial<Parameters<typeof openApp>[0]> = {},
) {
  const pages = options.pages ?? [plan];
  const app = await openApp({
    pages,
    at: addressOf(pages[0] ?? plan),
    ...options,
    more: {
      // Told of a change to a page, the tree asks for the page again.
      [`GET ${W}/pages`]: ({ query }) =>
        listOf(pages.filter(({ id }) => query["ids"]?.includes(id))),
      ...server.handlers,
      ...options.more,
    },
  });
  await screen.findByRole("heading", { level: 1 });
  /** What the server says of the page on the socket of the workspace after a change to its comments. */
  const told = () => app.say({ type: "pages_changed", page_ids: [plan.id] });
  return { ...app, told };
}

/**
 * The room under the title of the page, as it is now. It is drawn anew when the code of the threads
 * arrives, so ask for it again after anything that brings a first thread or a field.
 */
export const onPage = () => screen.getByRole("region", { name: "Comments on this page" });

/** The thread with that name, wherever it is shown, once it is there. */
export const thread = (name: string | RegExp) => screen.findByRole("article", { name });

/** The panel with all comments, once the button of the top bar was pressed. */
export const panel = () => screen.findByRole("complementary", { name: "Comments" });

/** The names of the threads that a part of the screen lists, as a screen reader hears them. */
export const threadNames = (part: HTMLElement): (string | null)[] =>
  within(part)
    .queryAllByRole("article")
    .map((one) => one.getAttribute("aria-label"));

/** The field in which a comment is written, by its name. */
export const field = (name: string) => screen.findByRole("textbox", { name });
