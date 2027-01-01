import "./field.css";

import type { Editor } from "@tiptap/core";
import { Selection } from "@tiptap/pm/state";
import { useCallback, useEffect, useRef, useState } from "react";

import { limits } from "@/api/limits";
import type { Inline, PageId, ThreadId, UserId } from "@/api/types";
import { Button } from "@/ui";

import { focusText } from "../focusText";
import type { PageDirectory } from "../ui/pages/directory";
import { useEditorValue } from "../ui/useEditorValue";
import { measureOf, openField, type Send, send } from "./field";
import { type Opening, takesFocus } from "./opening";

/** The field is there to be written in, and goes on behind what it says. */
function goToEnd(editor: Editor): void {
  const { state, view } = editor;
  focusText(editor);
  view.dispatch(state.tr.setSelection(Selection.atEnd(state.doc)).scrollIntoView());
}

export interface CommentFieldProps {
  /**
   * Where the words are kept until the server has them: one name for each place that a comment
   * is written at. Whoever sends them forgets them with `dropCommentDraft` once they are stored.
   */
  place: string;
  /** The page that the comment is on. The words are kept with it: they can outlive their place. */
  page: PageId;
  /** The thread that the comment is in, or `null` for one that begins a thread. */
  thread: ThreadId | null;
  /** The name of the field for a screen reader, and what it says while it is empty. */
  label: string;
  /** What the button that sends says: "Comment", "Answer", "Save". */
  action: string;
  /** The comment that is being changed. A new one begins with nothing. */
  initial?: readonly Inline[] | undefined;
  /** The pages that "[[" and "@" offer; `null` where none are known. */
  pages: PageDirectory | null;
  /** What a person who is mentioned is called for this reader. */
  people: (id: UserId) => string | null;
  /** Why it is there, which says whether the caret is in it from the start. */
  opening: Opening;
  /** Why what was sent last was not taken, under the field. */
  problem: string | null;
  /** Enter or the button, with the comment (`Send`). */
  onSend: Send;
  /** Escape or "Cancel". The words stay kept for the place. */
  onClose: () => void;
}

const whole = new Intl.NumberFormat();

/** From so many letters on, the field says how many are left. */
const NEAR = limits.comment_chars - Math.floor(limits.comment_chars / 10);

interface FootProps {
  editor: Editor;
  action: string;
  onSend: Send;
  onClose: () => void;
}

/** Under the text: how much room is left when it gets short, and the two buttons. */
function Foot({ editor, action, onSend, onClose }: FootProps) {
  const { letters, people, fits } = useEditorValue(editor, measureOf);
  const left = limits.comment_chars - letters;
  return (
    <div className="cmf-foot">
      {letters >= NEAR && left >= 0 && <span className="cmf-count">{whole.format(left)} left</span>}
      {left < 0 && (
        <span role="status" className="cmf-count" data-over="">
          {whole.format(-left)} too many: a comment has at most {whole.format(limits.comment_chars)}{" "}
          characters
        </span>
      )}
      {people > limits.comment_people && (
        <span role="status" className="cmf-count" data-over="">
          A comment mentions at most {whole.format(limits.comment_people)} people
        </span>
      )}
      <Button size="sm" variant="ghost" onClick={onClose}>
        Cancel
      </Button>
      <Button size="sm" variant="primary" disabled={!fits} onClick={() => send(editor, onSend)}>
        {action}
      </Button>
    </div>
  );
}

/**
 * A field to write a comment in: the marks of a page's text by their keys, links to pages by "[["
 * and "@", an address that becomes a link. Enter sends, Shift Enter ends a line, Escape closes.
 * What is typed is kept for `place` with every letter, so closing it, or the page, loses nothing.
 *
 * It sends and forgets nothing itself: whoever shows it takes the comment, shows what becomes of
 * it, and opens the field anew with the same `place` if the server refused, where the words are
 * then. A field that is to begin anew gets another `key`.
 */
export function CommentField({
  place,
  page,
  thread,
  label,
  action,
  initial,
  pages,
  people,
  opening,
  problem,
  onSend,
  onClose,
}: CommentFieldProps) {
  const [editor, setEditor] = useState<Editor | null>(null);
  // What the field calls is what its owner gave last, also for a key that was pressed since.
  const latest = useRef({ onSend, onClose, people });
  useEffect(() => {
    latest.current = { onSend, onClose, people };
  });
  // What it begins with is read once, when it opens: its owner gives the same comment each time.
  const first = useRef({ initial: initial ?? [], opening });
  const mount = useCallback(
    (element: HTMLDivElement | null) => {
      if (element === null) return undefined;
      const made = openField(element, {
        place,
        page,
        thread,
        label,
        initial: first.current.initial,
        pages,
        people: (id) => latest.current.people(id),
        send: (said, words) => latest.current.onSend(said, words),
        close: () => latest.current.onClose(),
      });
      if (takesFocus(first.current.opening)) goToEnd(made);
      setEditor(made);
      return () => {
        setEditor(null);
        made.destroy();
      };
    },
    [place, page, thread, label, pages],
  );
  return (
    <div className="cmf">
      <div ref={mount} className="cmf-text" />
      {editor !== null && (
        <Foot editor={editor} action={action} onSend={onSend} onClose={onClose} />
      )}
      {problem !== null && (
        <p role="alert" className="cmf-problem">
          {problem}
        </p>
      )}
    </div>
  );
}
