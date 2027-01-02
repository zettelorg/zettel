import "./line.css";

import { useInfiniteQuery } from "@tanstack/react-query";
import { MessageSquare } from "lucide-react";
import { type ReactNode, useState } from "react";

import type { PageId, PageNode } from "@/api/types";
import { type CommentFieldProps, loadCommentField } from "@/editor";
import { atLeastLevel } from "@/features/sharing";
import { commentDraftsOf } from "@/api/comment-drafts";
import { fetched } from "@/lib/fetched-code";
import { later } from "@/lib/later";
import { NARROW_QUERY, useMediaQuery } from "@/lib/useMediaQuery";
import { Button, cx, Icon, Lost, VisuallyHidden } from "@/ui";

import { threadsQuery, useWhere } from "./queries";
import type { PageCommentsState } from "./use-comments";
import { countWords } from "./words";

/**
 * What a page needs of its comments to be drawn: the button of the top bar with its number, and
 * the line under the title. Everything else, the threads, the panel and the field, is fetched
 * when a page has comments or somebody asks for them.
 */
const code = fetched(() => import("./root"));
const useRoot = later(code);

/** Fetches that code ahead, when somebody points at a way into it. */
const prepare = (): void => {
  void code().catch(() => undefined);
};

/** The same with the field, for the line that becomes one. */
const prepareToWrite = (): void => {
  prepare();
  loadCommentField();
};

export interface CommentsButtonProps {
  page: PageId;
  comments: PageCommentsState;
}

interface OpenerProps extends CommentsButtonProps {
  /** Under the title there is room for the word beside the picture. */
  withWord: boolean;
}

/**
 * What the button is called where it does not show its word, and the size that it has with nothing
 * but its picture, which is that of an `IconButton`.
 */
const bare = (count: ReturnType<typeof countWords>) =>
  count === null ? { name: "Comments", size: "w-control px-0!" } : { name: count.said, size: "" };

/**
 * The button that shows all comments of a page, with the number of its open threads if there
 * are any: "Comments, 3 open" for a screen reader, or "Comments 3 open" where it shows its word.
 */
function Opener({ page, comments, withWord }: OpenerProps) {
  const asked = useInfiniteQuery(threadsQuery(useWhere(page), "open"));
  const count = countWords(asked.data?.pages.at(-1)?.open_threads ?? 0);
  // With its word the button is named by what it shows.
  const named = withWord ? null : bare(count);
  const ways = { onPointerEnter: prepare, onFocus: prepare, onClick: comments.toggle };
  // One button whatever it shows: another one in its place would lose the focus.
  return (
    <Button
      variant="ghost"
      aria-label={named?.name}
      aria-pressed={comments.panel.is !== "closed"}
      iconStart={<Icon icon={MessageSquare} />}
      // The fill of a button that is pressed, as an `IconButton` has it.
      className={cx("aria-pressed:bg-selected aria-pressed:text-selected-ink", named?.size)}
      {...ways}
    >
      {withWord && "Comments"}
      {count !== null && <Count shown={count.shown} isNamed={!withWord} />}
    </Button>
  );
}

/**
 * The number on that button. Beside the word it is read out as "Comments 3 open". The spaces
 * stand between the pieces and in none of them: at the edge of a piece not every reader keeps
 * one, and some put one around a piece that is hidden, which a comma would not stand.
 */
function Count({ shown, isNamed }: { shown: string; isNamed: boolean }) {
  if (isNamed) return shown;
  return (
    <>
      {" "}
      <span>{shown}</span> <VisuallyHidden>open</VisuallyHidden>
    </>
  );
}

/**
 * That button in the top bar. Where the sidebar is a drawer the bar is full: the button stands
 * under the title then, with the comments of the page (`PageComments`).
 */
export function CommentsButton(props: CommentsButtonProps) {
  const narrow = useMediaQuery(NARROW_QUERY);
  return narrow ? null : <Opener {...props} withWord={false} />;
}

interface LoadFailureProps {
  onAgain: () => void;
  isAsking: boolean;
}

/** In place of comments that could not be loaded. The text of the page is not touched by it. */
export function LoadFailure({ onAgain, isAsking }: LoadFailureProps) {
  return (
    <p className="cm-load-failure">
      <span role="alert">Could not load the comments</span>
      <Button variant="ghost" size="sm" loading={isAsking} onClick={onAgain}>
        Try again
      </Button>
    </p>
  );
}

export interface PageCommentsProps {
  node: PageNode;
  /** The pages that a field offers behind "[[" and "@"; `null` where nothing is written. */
  pages: CommentFieldProps["pages"];
  /** A page in the trash shows its comments and takes none. */
  trashed: boolean;
  /** What the panel shows, and what the text of the page knows of its comments. */
  comments: PageCommentsState;
}

/**
 * The comments of a page: under its title the threads about the page as a whole and the quiet
 * line that begins one, and the panel of the shell while it is asked for: with all threads, with
 * one, or with the field for a comment on marked words.
 * Whoever may only read gets no line and no field. On a narrow screen the button that shows the
 * panel is here, above them, because the top bar has no room for it.
 */
export function PageComments(props: PageCommentsProps) {
  const narrow = useMediaQuery(NARROW_QUERY);
  return (
    <>
      {narrow && (
        <p className="cm-opener">
          <Opener page={props.node.id} comments={props.comments} withWord />
        </p>
      )}
      <UnderTitle {...props} />
    </>
  );
}

interface ThreadsProps extends PageCommentsProps {
  writesAtOnce: boolean;
  /** What stands there until their code has come. */
  waiting: ReactNode;
}

/** The threads and the panel. If their code does not come, the page is there without them. */
function Threads({ waiting, ...props }: ThreadsProps) {
  const root = useRoot();
  if (root.is === "here") return <root.parts.CommentsRoot {...props} />;
  if (root.is === "coming") return waiting;
  return (
    <section aria-label="Comments on this page" className="cm-onpage">
      <Lost code={root}>Could not load the comments.</Lost>
    </section>
  );
}

function UnderTitle(props: PageCommentsProps) {
  const { node, trashed, comments } = props;
  const asked = useInfiniteQuery(threadsQuery(useWhere(node.id), "open"));
  // The line was pressed: the field opens as soon as its code is there.
  const [isWanted, setWanted] = useState(false);
  const hasThreads = asked.data?.pages.some((part) => part.items.length > 0) ?? false;
  // Once the threads are drawn they stay: a field that somebody writes in does not go with the
  // last thread that another person deletes.
  const [isDrawn, setDrawn] = useState(false);
  // What somebody typed and did not send is on the screen again, wherever it was to go.
  const [hasDrafts] = useState(() => commentDraftsOf(node.id).length > 0);
  const isNeeded = hasThreads || hasDrafts || isWanted || comments.panel.is !== "closed";
  if (isNeeded && !isDrawn) setDrawn(true);
  const line =
    !trashed && atLeastLevel(node.level, "comment") ? (
      <section aria-label="Comments on this page" className="cm-onpage">
        <button
          type="button"
          className="cm-line"
          onPointerEnter={prepareToWrite}
          onFocus={prepareToWrite}
          onClick={() => setWanted(true)}
        >
          Add a comment…
        </button>
      </section>
    ) : null;
  if (isNeeded || isDrawn) return <Threads {...props} writesAtOnce={isWanted} waiting={line} />;
  if (asked.isError && asked.data === undefined) {
    return (
      <section aria-label="Comments on this page" className="cm-onpage">
        <LoadFailure onAgain={() => void asked.refetch()} isAsking={asked.isFetching} />
      </section>
    );
  }
  return line;
}
