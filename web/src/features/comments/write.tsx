import { Suspense, useRef, useState } from "react";

import type { Inline, ThreadId } from "@/api/types";
import { CommentField, type Opening } from "@/editor";
import { hasCommentDraft } from "@/api/comment-drafts";
import { isFocusFree } from "@/lib/focus-free";
import { Avatar } from "@/ui";

import { focusStill } from "@/lib/focus";
import { type Place, placeName, useDesk, type Written } from "./desk";
import type { Reader } from "./reader";
import { Said } from "./said";
import { useWatched } from "./watched";

interface WritingProps {
  place: Place;
  /** The name of the field, and what it says while it is empty. */
  label: string;
  /** What the button that sends says. */
  action: string;
  /** The comment that is being changed. */
  initial?: readonly Inline[] | undefined;
  reader: Reader;
  /** A person opened it, or what they had sent from it has come back. */
  opening: Opening;
  /** What stands under the field for now, in place of why the last comment was not taken. */
  problem?: string | null;
  onSend: (written: Written) => void;
  onClose: () => void;
}

const threadOf = (place: Place): ThreadId | null => ("thread" in place ? place.thread : null);

/** The field for a comment at a place. Until its code is there, the room of one line is kept. */
export function Writing(props: WritingProps) {
  const { place, label, action, initial, reader, opening, problem = null, onSend, onClose } = props;
  const desk = useDesk();
  return (
    <Suspense fallback={<div className="cm-field-wait" aria-hidden="true" />}>
      <CommentField
        place={placeName(desk.where, place)}
        page={desk.where.page_id}
        thread={threadOf(place)}
        label={label}
        action={action}
        initial={initial}
        pages={reader.pages}
        people={reader.sources.person}
        opening={opening}
        problem={problem ?? desk.problem(place)}
        onSend={(said, words) => onSend({ said, words })}
        onClose={onClose}
      />
    </Suspense>
  );
}

interface PaleProps {
  text: readonly Inline[];
  reader: Reader;
}

/** A comment that is on its way to the server: pale, and said to be sent only when it is. */
export function Pale({ text, reader }: PaleProps) {
  return (
    <div className="cm-comment" data-pale="">
      <Avatar name={reader.me.name} size="sm" tone="ink" decorative />
      <div className="cm-body">
        <p className="cm-by">
          <bdi className="cm-name">{reader.me.name}</bdi>
          <span role="status"> · Sending…</span>
        </p>
        <Said text={text} sources={reader.sources} />
      </div>
    </div>
  );
}

interface WriteProps extends Pick<WritingProps, "label" | "action" | "reader"> {
  place: Exclude<Place, { at: "words" }>;
  /** What the quiet line says: "Add a comment…". */
  line: string;
  open: boolean;
  onOpen: (open: boolean) => void;
}

/**
 * The quiet line that becomes the field for a new comment or an answer. While what was written
 * is on its way there is neither: whoever shows the line draws the pale comment in its place. If
 * the server refuses, the field is there again with the words and the reason.
 */
export function Write({ place, line, label, action, reader, open, onOpen }: WriteProps) {
  const desk = useDesk();
  // The focus was in the field that has gone: it goes on to the line that stands there again.
  const returning = useRef(false);
  const [opening, setOpening] = useState<Opening>("asked");
  useWatched(open ? placeName(desk.where, place) : null);
  const close = () => {
    returning.current = true;
    onOpen(false);
  };
  if (desk.sending(place) !== null) return null;
  if (open) {
    return (
      <Writing
        place={place}
        label={label}
        action={action}
        reader={reader}
        opening={opening}
        onSend={(written) => {
          setOpening("returned");
          desk.send(place, written, close);
        }}
        onClose={close}
      />
    );
  }
  const kept = hasCommentDraft(placeName(desk.where, place));
  return (
    <button
      ref={(button) => {
        // Whoever went on to something else meanwhile keeps the focus there.
        if (returning.current && isFocusFree()) focusStill(button);
        returning.current = false;
      }}
      type="button"
      className="cm-line"
      onClick={() => {
        setOpening("asked");
        onOpen(true);
      }}
    >
      {kept ? "Go on writing…" : line}
    </button>
  );
}
