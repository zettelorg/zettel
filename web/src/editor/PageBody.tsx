import { useQueryClient } from "@tanstack/react-query";
import { Editor } from "@tiptap/core";
import {
  type ReactNode,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";

import { keys } from "@/api/keys";
import type { AccessLevel, BlockId, PageId, WorkspaceId } from "@/api/types";
import { reload } from "@/lib/leave";
import { Button, Callout, Skeleton, VisuallyHidden } from "@/ui";

import { comeBack, type Left, leftAt } from "./caretLeft";
import { pageEditorOptions, pageExtensions } from "./extensions";
import { bodyOf } from "./collab/body";
import { askPage } from "./session/ask";
import { wholeText } from "./session/copy-offer";
import { copiedWords, useCopying } from "./session/copying";
import { mayWrite } from "./session/document";
import type { StopReason, Waiting } from "./session/machine";
import { pool } from "./session/pages";
import type { Body, Session, View } from "./session/session";
import type { Maker, Typing } from "./session/view";
import "./session/session.css";
import { useLed } from "./useLed";
import type { BlockUiOptions, PageDirectory, TextComments, TextHelp } from "./ui";
import { Databases } from "./ui/rows/Databases";
import { createDatabasePlaces, type DatabasePlaces } from "./ui/rows/places";
import { pageFolds } from "./ui/pageFolds";
import { pageFiles } from "./ui/files/pageFiles";
import type { LinkSource } from "./ui/shown/link/links";
import { pageLinks } from "./ui/shown/link/pageLinks";

export interface PageBodyProps {
  workspace: WorkspaceId;
  page: PageId;
  /** What the person may do with the page, as the tree has it. The socket has the last word. */
  level: AccessLevel;
  /** The pages of the workspace, for links to them. Keep it the same object while it is the same. */
  pages: PageDirectory;
  /** What the server knows of where the links of the page lead. The same object, as `pages` is. */
  links: LinkSource;
  /** The comments on the page. The same object, as `pages` is. `null` where none are shown. */
  comments: TextComments | null;
  /** Whoever helps with the text. The same object, as `pages` is. `null` where nobody does. */
  help: TextHelp | null;
  /** Draws the rows of databases in the text, and chooses one for it. It is asked once there is such a thing. */
  databases: (places: DatabasePlaces) => ReactNode;
  /**
   * Who made the page, once the page itself has said: `null` until then. Of a page that turns out
   * to be gone, only whoever made it gets all of its text to copy.
   */
  maker: Maker | null;
  /** The mention that somebody was led to, which the text shows once. `null` for the page as a whole. */
  mention: BlockId | null;
}

const NO_ROOM = "You have too many pages open";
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
  too_large_here: {
    title: "This page is too large for this server",
    // Not "nothing is lost": words that were on their way are shown above, for copying.
    text: () =>
      "It takes more memory than the server has for one page. What is stored stays: the page opens again when the server has more. Whoever runs the server can change that.",
    again: null,
  },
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
  typing: Typing;
  /** What the blocks need of the app. The same object while it is the same. */
  around: BlockUiOptions;
  mention: BlockId | null;
  /** Whether the person may write here, also while the text takes no typing yet. */
  writes: boolean;
}

/**
 * The editor on a document. It is made when the document has its text and not before: an editor on
 * an empty document would write a first line into it, and send that to everybody. A document that
 * was given up takes typing for a moment more, so the focus stays in the text, and no key is caught
 * anywhere. Nothing of that is typed again in the next document: it is put on offer.
 */
function Text({ body, typing, around, mention, writes }: TextProps) {
  const place = useRef<HTMLDivElement>(null);
  const editor = useRef<Editor | null>(null);
  const left = useRef<Left | null>(null);
  useEffect(() => {
    if (place.current === null) return undefined;
    const made = new Editor({
      ...pageEditorOptions,
      element: place.current,
      extensions: pageExtensions(body, around),
      editable: false,
    });
    editor.current = made;
    return () => {
      // The text goes with the focus in it: the next one has it.
      if (made.view.hasFocus()) left.current = leftAt(made);
      editor.current = null;
      made.destroy();
    };
  }, [body, around]);
  const said = useLed(editor, left, { mention, writes, body, around });
  useEffect(() => {
    const [now, text] = [editor.current, place.current];
    if (now === null || text === null) return undefined;
    const editable = typing !== "closed";
    // The browser takes the focus from a text that takes no typing. That is not the person's doing.
    if (!editable && now.isEditable && now.view.hasFocus()) left.current = leftAt(now);
    if (now.isEditable !== editable) now.setEditable(editable);
    if (typing === "open" && left.current !== null) {
      comeBack(now, left.current);
      left.current = null;
    }
    // Once the person has gone elsewhere, the focus does not come back by itself.
    const elsewhere = ({ target }: FocusEvent) => {
      if (target instanceof Node && !text.contains(target)) left.current = null;
    };
    document.addEventListener("focusin", elsewhere);
    return () => document.removeEventListener("focusin", elsewhere);
  }, [typing, body, around]);
  // No ancestor of the text may have a transform: what is drawn around the blocks is placed by the
  // window's own coordinates.
  return (
    <>
      {/* There before it says something, or nobody would hear it. */}
      {mention !== null && <VisuallyHidden role="status">{said}</VisuallyHidden>}
      <div ref={place} className="mt-6" />
    </>
  );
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
 * and sent when the page goes on, which is said to whoever can type. The top bar says it aloud, once.
 */
function NoRoom({ writes }: { writes: boolean }) {
  return (
    <div className="mt-6">
      <Callout tone="warn" title={NO_ROOM}>
        <p className="mt-0.5 text-pretty text-ink-muted">
          {MAKE_ROOM}
          {writes && " What you type here meanwhile is kept, and saved then."}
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

function Open({ session, workspace, page, level, mention, ...given }: OpenProps) {
  const { pages, links, comments, help, databases } = given;
  const [places] = useState(createDatabasePlaces);
  const view = useSyncExternalStore(
    (listener) => session.subscribe(listener),
    () => session.view,
  );
  const around = useMemo(
    () => ({
      pages,
      comments,
      help,
      databases: places,
      links: pageLinks(links),
      files: pageFiles(workspace, page),
      folds: pageFolds(page),
    }),
    [pages, comments, help, places, links, workspace, page],
  );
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
        : waiting === "room" && <NoRoom writes={mayWrite(level) && view.typing !== "closed"} />}
      {view.body !== null && (
        <Shown body={view.body} last={stopped === "unreadable"}>
          <Text
            body={view.body}
            typing={mayWrite(level) ? view.typing : "closed"}
            writes={mayWrite(level)}
            around={around}
            mention={mention}
          />
        </Shown>
      )}
      <Databases places={places} draw={databases} />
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
  const { workspace, page, maker } = props;
  const session = useSyncExternalStore(
    (listener) => pool.subscribe(listener),
    () => pool.get(page),
  );
  useEffect(() => pool.hold(workspace, page).release, [workspace, page]);
  useEffect(() => {
    if (maker !== null) pool.heard(page, maker);
  }, [page, maker]);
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
