import { useQueryClient } from "@tanstack/react-query";
import { Editor } from "@tiptap/core";
import {
  type ReactNode,
  type RefObject,
  useEffect,
  useId,
  useMemo,
  useRef,
  useSyncExternalStore,
} from "react";

import { keys } from "@/api/keys";
import type { AccessLevel, PageId, WorkspaceId } from "@/api/types";
import { reload } from "@/lib/leave";
import { Button, Callout, Skeleton } from "@/ui";

import { type Caret, caretOf, type Key, putCaret, replay, typedKey } from "./carry";
import { pageEditorOptions, pageExtensions } from "./extensions";
import { bodyOf } from "./collab/body";
import { askPage } from "./session/ask";
import { wholeText } from "./session/copy-offer";
import { copiedWords, useCopying } from "./session/copying";
import { mayWrite } from "./session/document";
import type { StopReason, Waiting } from "./session/machine";
import { pool } from "./session/pages";
import type { Body, Session, View } from "./session/session";
import "./session/session.css";
import type { FileStore, PageDirectory } from "./ui";
import { pageFiles } from "./ui/files/pageFiles";

export interface PageBodyProps {
  workspace: WorkspaceId;
  page: PageId;
  /** What the person may do with the page, as the tree has it. The socket has the last word. */
  level: AccessLevel;
  /** The pages of the workspace, for links to them. Keep it the same object while it is the same. */
  pages: PageDirectory;
}

const NO_ROOM = "You have too many large pages open";
const MAKE_ROOM = "Close one, and this one goes on.";

/** What an opening page says while it waits to try again. */
const waitingWords = {
  retry: "The text of this page has not arrived yet. Trying again.",
  answer: "The text of this page has not arrived yet. Trying again.",
  sign_in: "The text of this page has not arrived yet. Trying again.",
  room: `${NO_ROOM}. ${MAKE_ROOM}`,
} as const satisfies Record<Waiting, string>;

/** In place of the text until it is there. Drawn only when that takes a moment. */
function Opening({ waiting }: { waiting: Waiting | null }) {
  return (
    <div className="mt-8">
      <div
        role="status"
        aria-label="Loading the text"
        aria-busy="true"
        className="flex flex-col gap-4"
      >
        <Skeleton className="w-11/12" />
        <Skeleton className="w-full" />
        <Skeleton className="w-4/5" />
        <Skeleton className="w-3/5" />
      </div>
      <p role="status" className="mt-6 text-sm text-ink-muted">
        {waiting !== null && waitingWords[waiting]}
      </p>
    </div>
  );
}

interface Stop {
  title: string;
  /** `read`: a sentence that says the text can still be read, or nothing when there is none. */
  text: (read: string) => string;
  /** What the button that loads the app anew says, or `null` when that would not help. */
  again: string | null;
}

const READ_ON = "What is on the page can still be read. ";
const FULL: Stop = {
  title: "This page is full",
  text: (read) => `It has no room for more. ${read}Reload, and move some of it to another page.`,
  again: "Reload page",
};

/** What a page says when it has stopped for good. Nothing for a page that is shown no more. */
const stops = {
  invalid: {
    title: "This page has stopped saving",
    text: (read) =>
      `Something went wrong between this tab and the server. ${read}Reload to go on writing.`,
    again: "Reload page",
  },
  update_too_large: {
    title: "That change was too large to save",
    text: (read) => `${read}Reload, and add it in smaller parts.`,
    again: "Reload page",
  },
  document_full: FULL,
  too_large: FULL,
  unreadable: {
    title: "The text of this page cannot be read",
    text: () => "It is damaged on the server. Nothing you did here caused that.",
    again: null,
  },
  other_schema: {
    title: "Zettel was updated",
    text: (read) =>
      `This tab runs an older version, which can no longer save to this page. ${read}Reload to get the new one.`,
    again: "Reload",
  },
  forbidden: null,
  gone: null,
} as const satisfies Record<StopReason, Stop | null>;

/** Said aloud when it appears: the text has just stopped taking what is typed. */
function Stopped({ why, hasText }: { why: StopReason; hasText: boolean }) {
  const stop: Stop | null = stops[why];
  if (stop === null) return null;
  const { again } = stop;
  return (
    <div role="status" className="mt-6">
      <Callout
        tone="warn"
        title={stop.title}
        action={
          again !== null && (
            <Button size="sm" onClick={reload}>
              {again}
            </Button>
          )
        }
      >
        <p className="mt-0.5 text-pretty text-ink-muted">{stop.text(hasText ? READ_ON : "")}</p>
      </Callout>
    </div>
  );
}

interface TextProps {
  body: Body;
  editable: boolean;
  /** Whether `body` was given up and is only shown until the next one has its text. */
  renewing: boolean;
  pages: PageDirectory;
  files: FileStore;
}

/** What the editor of the next document takes over from the one before. */
interface Carried {
  hadFocus: boolean;
  caret: Caret | null;
  keys: Key[];
}

/**
 * Keeps what somebody types while there is no document to type into: the one on screen was given
 * up, and the next has not got its text yet. `carried.hadFocus` follows the focus of the text.
 */
function useKeysBetween(
  place: RefObject<HTMLElement | null>,
  renewing: boolean,
  carried: RefObject<Carried>,
) {
  useEffect(() => {
    const text = place.current;
    if (text === null) return undefined;
    const stop = new AbortController();
    const { signal } = stop;
    const entered = () => {
      carried.current.hadFocus = true;
    };
    text.addEventListener("focusin", entered, { signal });
    // The text loses the focus by itself when it stops taking typing. That is not the person's doing.
    const left = () => {
      if (!renewing) carried.current.hadFocus = false;
    };
    text.addEventListener("focusout", left, { signal });
    const pressed = (event: KeyboardEvent) => {
      const key = renewing && carried.current.hadFocus ? typedKey(event) : null;
      if (key === null) return;
      event.preventDefault();
      carried.current.keys.push(key);
    };
    document.addEventListener("keydown", pressed, { capture: true, signal });
    return () => stop.abort();
  }, [place, renewing, carried]);
}

/**
 * The editor on a document. It is made when the document has its text and not before: an editor on
 * an empty document would write a first line into it, and send that to everybody. When a document
 * takes the place of another, the caret is where it was, and what was typed in between is typed.
 */
function Text({ body, editable, renewing, pages, files }: TextProps) {
  const place = useRef<HTMLDivElement>(null);
  const editor = useRef<Editor | null>(null);
  const carried = useRef<Carried>({ hadFocus: false, caret: null, keys: [] });
  useKeysBetween(place, renewing, carried);
  useEffect(() => {
    if (place.current === null) return undefined;
    const made = new Editor({
      ...pageEditorOptions,
      element: place.current,
      extensions: pageExtensions(body, { pages, files }),
      editable: false,
    });
    editor.current = made;
    // The same object for as long as the text is drawn.
    const next = carried.current;
    return () => {
      next.caret = caretOf(made);
      editor.current = null;
      made.destroy();
    };
  }, [body, pages, files]);
  useEffect(() => {
    const now = editor.current;
    if (now === null) return;
    if (now.isEditable !== editable) now.setEditable(editable);
    if (!editable || renewing) return;
    // The document takes typing. If the one before it had the caret, this one has it now.
    const { caret, keys, hadFocus } = carried.current;
    carried.current.caret = null;
    carried.current.keys = [];
    if (caret === null || !hadFocus) return;
    putCaret(now, caret);
    now.view.focus();
    replay(now, keys);
  }, [editable, renewing, body, pages, files]);
  // No ancestor of the text may have a transform: what is drawn around the blocks is placed by the
  // window's own coordinates.
  return <div ref={place} className="mt-6" />;
}

/**
 * What the editor still shows of a page whose text cannot be read on the server any more. It is all
 * that this tab has of it, so it stands under a name of its own, to read and to copy.
 */
function LastShown({ body, children }: { body: Body; children: ReactNode }) {
  const heading = useId();
  const place = useRef<HTMLDivElement>(null);
  const { outcome, copy } = useCopying(() => {
    if (place.current) window.getSelection()?.selectAllChildren(place.current);
  });
  return (
    <section aria-labelledby={heading} className="mt-8">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <h2 id={heading} className="mr-auto text-sm font-semibold text-ink-muted">
          What was on your screen
        </h2>
        <p role="status" className="text-xs text-ink-muted">
          {copiedWords[outcome]}
        </p>
        <Button size="sm" onClick={() => void copy(wholeText(bodyOf(body.doc)))}>
          Copy as text
        </Button>
      </div>
      <div ref={place}>{children}</div>
    </section>
  );
}

/**
 * Above a text that waits for room on the server. Nothing is lost meanwhile: what is typed is kept,
 * and sent when the page goes on. The top bar says it aloud, once.
 */
function NoRoom() {
  return (
    <div className="mt-6">
      <Callout tone="warn" title={NO_ROOM}>
        <p className="mt-0.5 text-pretty text-ink-muted">
          {MAKE_ROOM} What you type here meanwhile is kept, and saved then.
        </p>
      </Callout>
    </div>
  );
}

function stoppedFor(view: View): StopReason | null {
  const { phase } = view;
  return phase.is === "stopped" ? phase.why : null;
}

function waitingFor({ phase }: View): Waiting | null {
  return phase.is === "offline" ? phase.waiting : null;
}

interface OpenProps extends PageBodyProps {
  session: Session;
}

/**
 * A page that cannot be read any more is asked for anew: the screen shows what became of it. If it
 * can be read after all, as when the right to it came back meanwhile, it is opened again.
 */
function useGone(isGone: boolean, workspace: WorkspaceId, page: PageId): void {
  const client = useQueryClient();
  useEffect(() => {
    if (!isGone) return undefined;
    let isAsking = true;
    void client.invalidateQueries({ queryKey: keys.page(workspace, page) });
    void askPage(workspace, page).then((answer) => {
      if (isAsking && answer === "there") pool.reopen(workspace, page);
    });
    return () => {
      isAsking = false;
    };
  }, [isGone, client, workspace, page]);
}

function Open({ session, workspace, page, level, pages }: OpenProps) {
  const view = useSyncExternalStore(
    (listener) => session.subscribe(listener),
    () => session.view,
  );
  const files = useMemo(() => pageFiles(workspace, page), [workspace, page]);
  const stopped = stoppedFor(view);
  const waiting = waitingFor(view);
  const isGone = stopped === "gone" || stopped === "forbidden";
  useGone(isGone, workspace, page);
  if (isGone) return null;
  return (
    <>
      {stopped !== null && <Stopped why={stopped} hasText={view.body !== null} />}
      {view.body === null
        ? stopped === null && <Opening waiting={waiting} />
        : waiting === "room" && <NoRoom />}
      {view.body !== null && (
        <Shown body={view.body} last={stopped === "unreadable"}>
          <Text
            body={view.body}
            editable={view.editable && mayWrite(level)}
            renewing={view.renewing}
            pages={pages}
            files={files}
          />
        </Shown>
      )}
    </>
  );
}

/** The text as it is, or, when it is the last of a page that cannot be read, under its heading. */
function Shown({ body, last, children }: { body: Body; last: boolean; children: ReactNode }) {
  return last ? <LastShown body={body}>{children}</LastShown> : children;
}

/**
 * The text of a page: a skeleton until the server has said `ready`, then the editor. The page stays
 * open in the pool when this is gone, so that coming back to it shows its text at once.
 */
export function PageBody(props: PageBodyProps) {
  const { workspace, page } = props;
  const session = useSyncExternalStore(
    (listener) => pool.subscribe(listener),
    () => pool.get(page),
  );
  useEffect(() => pool.hold(workspace, page).release, [workspace, page]);
  if (session === null) return <Opening waiting={null} />;
  // A page that is opened anew has another session, and starts as a page that is opened.
  return <Open key={numberOf(session)} session={session} {...props} />;
}

const numbers = new WeakMap<Session, number>();
let sessions = 0;

/** A number for each session, to tell one from the next of the same page. */
function numberOf(session: Session): number {
  const known = numbers.get(session);
  if (known !== undefined) return known;
  sessions += 1;
  numbers.set(session, sessions);
  return sessions;
}
