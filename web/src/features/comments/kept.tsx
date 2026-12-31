import { useState, type ReactNode } from "react";

import type { PageId } from "@/api/types";
import { copyTyped } from "@/features/tree";
import { type CommentDraft, commentDraftsOf, dropCommentDraft } from "@/api/comment-drafts";
import { Button, cx } from "@/ui";

interface KeptProps {
  draft: CommentDraft;
  /** The sentence about it, around the words. */
  children: (words: ReactNode) => ReactNode;
  /** It was put away. Others can be kept there by now, from another tab. */
  onGone: () => void;
  className?: string;
}

/**
 * Words that were typed for a comment and never sent, where there is no field that they could be
 * in: to copy them or to put them away, as for the title of a page.
 */
export function KeptComment({ draft, children, onGone, className }: KeptProps) {
  const { place, text, words } = draft;
  return (
    <div className={cx("flex flex-wrap items-center gap-2 text-sm text-ink-muted", className)}>
      <p className="min-w-0 wrap-anywhere">
        {children(
          <>
            “<bdi>{text}</bdi>”
          </>,
        )}
      </p>
      <Button size="sm" onClick={() => void copyTyped(text, "Comment copied")}>
        Copy comment
      </Button>
      <Button
        size="sm"
        variant="ghost"
        onClick={() => {
          dropCommentDraft(place, words);
          onGone();
        }}
      >
        Put it away
      </Button>
    </div>
  );
}

/**
 * All that somebody wrote for the comments of a page which cannot be opened any more, on the screen
 * that stands in its place. It is their own text and in this browser alone, so it says nothing about
 * the page.
 */
export function KeptComments({ page }: { page: PageId }) {
  const [drafts, setDrafts] = useState(() => commentDraftsOf(page));
  return drafts.map((draft) => (
    <KeptComment
      key={draft.place}
      draft={draft}
      onGone={() => setDrafts(commentDraftsOf(page))}
      className="mt-3 justify-center"
    >
      {(words) => <>You wrote the comment {words} here, which was not sent.</>}
    </KeptComment>
  ));
}
