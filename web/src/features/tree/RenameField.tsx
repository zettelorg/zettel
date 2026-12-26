import { useRef, type KeyboardEvent } from "react";

import type { PageTitle } from "@/api/types";

/** The longest title the server takes. */
const LONGEST_TITLE = 500;

export interface RenameFieldProps {
  title: PageTitle;
  /** The person is done: with a new title, or with `null` when they gave up. */
  onDone: (title: PageTitle | null) => void;
}

/**
 * The title of a page, to type over, in place of the row's text. Enter and leaving the field keep
 * what was typed, Escape gives up. While an input method is still composing a character, Enter
 * belongs to it and keeps nothing.
 */
export function RenameField({ title, onDone }: RenameFieldProps) {
  // Enter takes the field away, which also takes focus from it: only the first of the two counts.
  const done = useRef(false);
  const finish = (next: PageTitle | null) => {
    if (done.current) return;
    done.current = true;
    onDone(next);
  };

  function onKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    // The keys are the field's: the tree around it must not move, open or rename anything.
    event.stopPropagation();
    if (event.nativeEvent.isComposing) return;
    if (event.key === "Enter") finish(event.currentTarget.value.trim());
    if (event.key === "Escape") finish(null);
  }

  return (
    <input
      ref={(field) => {
        field?.focus();
        field?.select();
      }}
      aria-label="Title of the page"
      defaultValue={title}
      maxLength={LONGEST_TITLE}
      dir="auto"
      placeholder="Untitled"
      onKeyDown={onKeyDown}
      onBlur={(event) => finish(event.currentTarget.value.trim())}
      onClick={(event) => event.stopPropagation()}
      className="h-6 min-w-0 flex-1 rounded-xs bg-canvas px-1 text-ink outline-2 -outline-offset-1 outline-accent-text pointer-coarse:h-8 pointer-coarse:text-body"
    />
  );
}
