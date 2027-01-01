import { useEffect, useRef, useState, type KeyboardEvent } from "react";

import { PAGE_TITLE_MAX } from "@/api/single-line";
import type { PageId } from "@/api/types";
import { headingLook, PageHeading } from "@/lib/page-heading";
import { Button, FormError } from "@/ui";

import { focusStill } from "@/lib/focus";
import { shownName, UNTITLED } from "./names";
import type { TitleState } from "./title-state";
import { useTitle } from "./use-title";

/** One cell for the field and for the text that gives it its height. */
const cell = "col-start-1 row-start-1 min-w-0 wrap-anywhere whitespace-pre-wrap";

const counted = new Intl.NumberFormat();

interface NoticeProps {
  state: TitleState;
  /** Sends the text again. */
  onRetry: () => void;
  /** Sends the text over somebody else's title. */
  onInsist: () => void;
  /** Lets somebody else's title stand. */
  onGiveWay: () => void;
}

/**
 * What the field has to say about its text: that it is not the title the server has, with the
 * reason and the way on, or that what was put in was longer than a title may be.
 */
function Notice({ state, onRetry, onInsist, onGiveWay }: NoticeProps) {
  const { title, cut } = state;
  if (title.status === "taken") {
    return (
      <div className="mt-3 flex flex-wrap items-center gap-2">
        <FormError>
          Somebody else gave this page{" "}
          {title.theirs === "" ? "no title at all" : <bdi>“{title.theirs}”</bdi>} as its title while
          you were typing. Yours is not saved.
        </FormError>
        <Button onClick={onInsist}>Use mine</Button>
        <Button onClick={onGiveWay}>Use theirs</Button>
      </div>
    );
  }
  if (title.status === "failed") {
    return (
      <div className="mt-3 flex flex-wrap items-center gap-2">
        <FormError>
          {title.lost
            ? "We don't know if this title was saved: the server did not answer."
            : `This title was not saved. ${title.why}`}{" "}
          It stays here until it is.
        </FormError>
        <Button onClick={onRetry}>Try again</Button>
      </div>
    );
  }
  if (cut === 0) return null;
  return (
    <p role="status" className="mt-2 text-sm text-ink-muted">
      A title holds {counted.format(PAGE_TITLE_MAX)} characters. The last {counted.format(cut)} of
      what you put in {cut === 1 ? "was" : "were"} left out.
    </p>
  );
}

export interface TitleFieldProps {
  page: PageId;
  /** The title as the tree has it. */
  title: string;
  /** Beside another page it is no heading of the screen, and the window is not called after it. */
  stands?: "on_its_page" | "beside";
}

/**
 * The title of a page, to type over where it stands. It is sent a moment after the last key, and
 * at once when the field, the page or the window is left; Enter ends it, as a title is one line.
 * What was typed is never replaced by somebody else's change, and stays when it could not be
 * saved. What the server would refuse is put right as it is typed or pasted: a line break becomes
 * a space, and a text that is too long is cut, which the field says.
 *
 * The field is a text area as tall as its text: an invisible copy of the text in the same cell of
 * a grid gives both their height, so a long title wraps instead of scrolling away.
 */
export function TitleField({ page, title, stands = "on_its_page" }: TitleFieldProps) {
  const { session, state, shown } = useTitle(page, title);
  const field = useRef<HTMLTextAreaElement>(null);
  // A page without a title is there to be named: whoever arrives can type at once.
  const [arrival] = useState(() => (title === "" ? field : undefined));

  // The notice has buttons, and goes when the title is sent again or the person has chosen: by
  // a button, or by leaving the field for one, which sends the title again by itself. The button
  // that had the focus goes with it, and the focus is put where the person goes on, in the title.
  const noticed = state.title.status === "failed" || state.title.status === "taken";
  const hadNotice = useRef(noticed);
  useEffect(() => {
    const gone = hadNotice.current && !noticed;
    hadNotice.current = noticed;
    if (gone && document.activeElement === document.body) focusStill(field.current);
  }, [noticed]);

  function onKeyDown(event: KeyboardEvent<HTMLTextAreaElement>) {
    if (event.key !== "Enter") return;
    // While an input method composes, Enter belongs to it.
    if (event.nativeEvent.isComposing) return;
    event.preventDefault();
    session.flush();
  }

  const text = (
    <>
      <textarea
        ref={field}
        rows={1}
        aria-label="Title"
        dir="auto"
        value={shown}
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
    </>
  );
  return (
    <>
      {stands === "on_its_page" ? (
        <PageHeading
          title={shownName(shown)}
          place={page}
          arrival={arrival}
          size="page"
          className="grid"
        >
          {text}
        </PageHeading>
      ) : (
        <h2 className={`${headingLook("screen")} grid`}>{text}</h2>
      )}
      <Notice
        state={state}
        onRetry={() => session.flush()}
        onInsist={() => session.insist()}
        onGiveWay={() => session.giveWay()}
      />
    </>
  );
}
