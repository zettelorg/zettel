import { useRef, useState, type KeyboardEvent } from "react";

import type { PageId } from "@/api/types";
import { PageHeading } from "@/lib/page-heading";
import { Button, FormError } from "@/ui";

import { shownName, UNTITLED } from "./names";
import type { TitleDraft } from "./title-draft";
import { useTitle } from "./use-title";

/** The longest title the server takes. */
const LONGEST_TITLE = 500;

/** One cell for the field and for the text that gives it its height. */
const cell = "col-start-1 row-start-1 min-w-0 wrap-anywhere whitespace-pre-wrap";

/** Says that the title on the screen is not the one the server has, with the way to send it again. */
function NotSaved({ title, onRetry }: { title: TitleDraft; onRetry: () => void }) {
  if (title.status !== "failed") return null;
  return (
    <div className="mt-3 flex flex-wrap items-center gap-2">
      <FormError>
        {title.lost
          ? "We don't know if this title was saved. It stays here until it is."
          : "This title was not saved. It stays here until it is."}
      </FormError>
      <Button size="sm" onClick={onRetry}>
        Try again
      </Button>
    </div>
  );
}

export interface TitleFieldProps {
  page: PageId;
  /** The title as the tree has it. */
  title: string;
}

/**
 * The title of a page, to type over where it stands. It is sent a moment after the last key, and
 * at once when the field or the page is left; Enter ends it, as a title is one line. What was
 * typed is never replaced by somebody else's change, and stays when it could not be saved.
 *
 * The field is a text area as tall as its text: an invisible copy of the text in the same cell of
 * a grid gives both their height, so a long title wraps instead of scrolling away.
 */
export function TitleField({ page, title }: TitleFieldProps) {
  const { session, state, shown } = useTitle(page, title);
  const field = useRef<HTMLTextAreaElement>(null);
  // A page without a title is there to be named: whoever arrives can type at once.
  const [arrival] = useState(() => (title === "" ? field : undefined));

  function onKeyDown(event: KeyboardEvent<HTMLTextAreaElement>) {
    if (event.key !== "Enter") return;
    // While an input method composes, Enter belongs to it.
    if (event.nativeEvent.isComposing) return;
    event.preventDefault();
    session.flush();
  }

  return (
    <>
      <PageHeading
        title={shownName(shown)}
        place={page}
        arrival={arrival}
        size="page"
        className="grid"
      >
        <textarea
          ref={field}
          rows={1}
          aria-label="Title"
          dir="auto"
          value={shown}
          maxLength={LONGEST_TITLE}
          placeholder={UNTITLED}
          spellCheck
          onChange={(event) => session.typed(event.currentTarget.value)}
          onCompositionStart={() => session.composing(true)}
          onCompositionEnd={() => session.composing(false)}
          onBlur={() => session.flush()}
          onKeyDown={onKeyDown}
          className={`${cell} resize-none overflow-hidden bg-transparent outline-none`}
        />
        <span aria-hidden="true" dir="auto" className={`${cell} invisible`}>
          {shown === "" ? UNTITLED : shown}{" "}
        </span>
      </PageHeading>
      <NotSaved title={state.title} onRetry={() => session.flush()} />
    </>
  );
}
