import "./line.css";

import { useInfiniteQuery } from "@tanstack/react-query";
import { MessageSquare } from "lucide-react";
import { lazy, Suspense, useMemo, useState } from "react";

import type { PageId, PageNode } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { type CommentFieldProps, loadCommentField } from "@/editor";
import { atLeastLevel } from "@/features/sharing";
import { fetched } from "@/lib/fetched-code";
import { NARROW_QUERY, useMediaQuery } from "@/lib/useMediaQuery";
import { Button, cx, Icon, VisuallyHidden } from "@/ui";

import { threadsQuery, type Where } from "./queries";
import { countWords } from "./words";

/**
 * What a page needs of its comments to be drawn: the button of the top bar with its number, and
 * the line under the title. Everything else, the threads, the panel and the field, is fetched
 * when a page has comments or somebody asks for them.
 */
const code = fetched(() => import("./root"));
const Root = lazy(async () => ({ default: (await code()).CommentsRoot }));

/** Fetches that code ahead, when somebody points at a way into it. */
const prepare = (): void => {
  void code().catch(() => undefined);
};

/** The same with the field, for the line that becomes one. */
const prepareToWrite = (): void => {
  prepare();
  loadCommentField();
};

/** The page whose comments are shown, as the routes name it. */
export function useWhere(page: PageId): Where {
  const { id } = useWorkspace();
  return useMemo(() => ({ workspace_id: id, page_id: page }), [id, page]);
}

export interface CommentsButtonProps {
  page: PageId;
  /** Whether the panel with all comments of the page is shown. */
  open: boolean;
  onOpenChange: (open: boolean) => void;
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
function Opener({ page, open, onOpenChange, withWord }: OpenerProps) {
  const asked = useInfiniteQuery(threadsQuery(useWhere(page), "open"));
  const known = asked.data?.pages.reduce((sum, part) => sum + part.threads.length, 0) ?? 0;
  const count = countWords(known, asked.hasNextPage);
  // With its word the button is named by what it shows.
  const named = withWord ? null : bare(count);
  const ways = { onPointerEnter: prepare, onFocus: prepare, onClick: () => onOpenChange(!open) };
  // One button whatever it shows: another one in its place would lose the focus.
  return (
    <Button
      variant="ghost"
      aria-label={named?.name}
      aria-pressed={open}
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
  /** Whether the panel with all comments of the page is shown. */
  panel: boolean;
  onPanelChange: (open: boolean) => void;
}

/**
 * The comments of a page: under its title the threads about the page as a whole and the quiet
 * line that begins one, and, while `panel` says so, all of its threads in the panel of the shell.
 * Whoever may only read gets no line and no field. On a narrow screen the button that shows the
 * panel is here, above them, because the top bar has no room for it.
 */
export function PageComments(props: PageCommentsProps) {
  const narrow = useMediaQuery(NARROW_QUERY);
  return (
    <>
      {narrow && (
        <p className="cm-opener">
          <Opener
            page={props.node.id}
            open={props.panel}
            onOpenChange={props.onPanelChange}
            withWord
          />
        </p>
      )}
      <UnderTitle {...props} />
    </>
  );
}

function UnderTitle(props: PageCommentsProps) {
  const { node, trashed, panel } = props;
  const asked = useInfiniteQuery(threadsQuery(useWhere(node.id), "open"));
  // The line was pressed: the field opens as soon as its code is there.
  const [isWanted, setWanted] = useState(false);
  const hasThreads = asked.data?.pages.some((part) => part.threads.length > 0) ?? false;
  // Once the threads are drawn they stay: a field that somebody writes in does not go with the
  // last thread that another person deletes.
  const [isDrawn, setDrawn] = useState(false);
  const isNeeded = hasThreads || isWanted || panel;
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
  if (isNeeded || isDrawn) {
    return (
      <Suspense fallback={line}>
        <Root {...props} writesAtOnce={isWanted} />
      </Suspense>
    );
  }
  if (asked.isError && asked.data === undefined) {
    return (
      <section aria-label="Comments on this page" className="cm-onpage">
        <LoadFailure onAgain={() => void asked.refetch()} isAsking={asked.isFetching} />
      </section>
    );
  }
  return line;
}
