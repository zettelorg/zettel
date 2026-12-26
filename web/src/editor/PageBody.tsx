import { useQueryClient } from "@tanstack/react-query";
import { Editor } from "@tiptap/core";
import { useEffect, useMemo, useRef, useSyncExternalStore } from "react";

import { keys } from "@/api/keys";
import type { AccessLevel, PageId, WorkspaceId } from "@/api/types";
import { reload } from "@/lib/leave";
import { Button, Callout, Skeleton } from "@/ui";

import { pageEditorOptions, pageExtensions } from "./extensions";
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

/** What an opening page says while it waits to try again. */
const waitingWords = {
  retry: "The text of this page has not arrived yet. Trying again.",
  answer: "The text of this page has not arrived yet. Trying again.",
  sign_in: "The text of this page has not arrived yet. Trying again.",
  room: "You have so many pages open that there is no room for this one. Close some, in other tabs too. Trying again in a while.",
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
  text: string;
  /** What the button that loads the app anew says, or `null` when that would not help. */
  again: string | null;
}

const READ_ON = "What is on the page can still be read.";

/** What a page says when it has stopped for good. Nothing for a page that is shown no more. */
const stops = {
  invalid: {
    title: "This page has stopped saving",
    text: `Something went wrong between this tab and the server. ${READ_ON} Reload to go on writing.`,
    again: "Reload page",
  },
  update_too_large: {
    title: "That change was too large to save",
    text: `${READ_ON} Reload, and add it in smaller parts.`,
    again: "Reload page",
  },
  document_full: {
    title: "This page is full",
    text: `It has no room for more. ${READ_ON} Reload, and move some of it to another page.`,
    again: "Reload page",
  },
  too_large: {
    title: "This page is full",
    text: `It has no room for more. ${READ_ON} Reload, and move some of it to another page.`,
    again: "Reload page",
  },
  too_large_here: {
    title: "This page is too large for this server",
    text: "It takes more memory than the server has for one page. Nothing is lost: it opens again when the server has more. Whoever runs the server can change that.",
    again: null,
  },
  unreadable: {
    title: "The text of this page cannot be read",
    text: "It is damaged on the server. Nothing you did here caused that.",
    again: null,
  },
  other_schema: {
    title: "Zettel was updated",
    text: `This tab runs an older version, which can no longer save to this page. ${READ_ON} Reload to get the new one.`,
    again: "Reload",
  },
  forbidden: null,
  gone: null,
} as const satisfies Record<StopReason, Stop | null>;

function Stopped({ why }: { why: StopReason }) {
  const stop: Stop | null = stops[why];
  if (stop === null) return null;
  const { again } = stop;
  return (
    <Callout
      tone="warn"
      title={stop.title}
      className="mt-6"
      action={
        again !== null && (
          <Button size="sm" onClick={reload}>
            {again}
          </Button>
        )
      }
    >
      <p className="mt-0.5 text-pretty text-ink-muted">{stop.text}</p>
    </Callout>
  );
}

interface TextProps {
  body: Body;
  editable: boolean;
  pages: PageDirectory;
  files: FileStore;
}

/**
 * The editor on a document. It is made when the document has its text and not before: an editor on
 * an empty document would write a first line into it, and send that to everybody.
 */
function Text({ body, editable, pages, files }: TextProps) {
  const place = useRef<HTMLDivElement>(null);
  const editor = useRef<Editor | null>(null);
  useEffect(() => {
    if (place.current === null) return undefined;
    const made = new Editor({
      ...pageEditorOptions,
      element: place.current,
      extensions: pageExtensions(body, { pages, files }),
      editable: false,
    });
    editor.current = made;
    return () => {
      editor.current = null;
      made.destroy();
    };
  }, [body, pages, files]);
  useEffect(() => {
    if (editor.current?.isEditable !== editable) editor.current?.setEditable(editable);
  }, [editable, body, pages, files]);
  // No ancestor of the text may have a transform: what is drawn around the blocks is placed by the
  // window's own coordinates.
  return <div ref={place} className="mt-6" />;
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

function Open({ session, workspace, page, level, pages }: OpenProps) {
  const view = useSyncExternalStore(
    (listener) => session.subscribe(listener),
    () => session.view,
  );
  const files = useMemo(() => pageFiles(workspace, page), [workspace, page]);
  const client = useQueryClient();
  const stopped = stoppedFor(view);
  const isGone = stopped === "gone" || stopped === "forbidden";
  useEffect(() => {
    // The screen asks for the page again, and shows what became of it.
    if (isGone) void client.invalidateQueries({ queryKey: keys.page(workspace, page) });
  }, [isGone, client, workspace, page]);
  if (isGone) return null;
  return (
    <>
      {stopped !== null && <Stopped why={stopped} />}
      {view.body === null ? (
        stopped === null && <Opening waiting={waitingFor(view)} />
      ) : (
        <Text
          body={view.body}
          editable={view.editable && mayWrite(level)}
          pages={pages}
          files={files}
        />
      )}
    </>
  );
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
  useEffect(() => {
    const held = pool.hold(workspace, page);
    const detach = held.session.attach();
    return () => {
      detach();
      held.release();
    };
  }, [workspace, page]);
  if (session === null) return <Opening waiting={null} />;
  return <Open key={page} session={session} {...props} />;
}
