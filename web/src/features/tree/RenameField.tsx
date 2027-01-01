import { useRef, useState, type KeyboardEvent } from "react";

import { onOneLine, PAGE_TITLE_MAX } from "@/api/single-line";
import type { PageId, PageTitle } from "@/api/types";
import { isSwitcherKey } from "@/lib/quick-open";

import { focusShown } from "@/lib/focus";
import { dropTitle, keepTitle, keptTitle, knownWith, type UnsavedTitle } from "./unsaved-titles";

export interface RenameFieldProps {
  page: PageId;
  title: PageTitle;
  /** The person is done: with a new title, or with `null` when they gave up. */
  onDone: (renamed: UnsavedTitle | null) => void;
}

/**
 * Takes focus with the whole title selected, once, when the field appears. It is one function
 * for every field and every drawing: React calls a new function again each time the row is drawn,
 * which would select everything anew while somebody is typing, and their next letter would
 * replace all they had typed.
 */
function takeFocus(field: HTMLInputElement | null): void {
  focusShown(field);
  field?.select();
}

/** What the field holds, as the server takes a title: on one line, without space around it. */
const typed = (field: HTMLInputElement) => onOneLine(field.value).trim();

/**
 * What the field begins with: a title that was typed before and never saved, as long as nobody
 * else has given the page another one since. Where somebody has, it stays kept for the field on
 * the page, which shows both and asks.
 */
function startOf(page: PageId, title: PageTitle): PageTitle {
  const kept = keptTitle(page);
  return kept?.known.includes(title) === true ? kept.title : title;
}

/** What was typed before and is not what the field begins with. */
function hiddenBehind(page: PageId, start: PageTitle): UnsavedTitle | undefined {
  const kept = keptTitle(page);
  return kept === null || kept.title === start ? undefined : kept;
}

/**
 * The title of a page, to type over, in place of the row's text. Enter and leaving the field keep
 * what was typed, Escape gives up. A field that is left as it was opened changes nothing: the
 * title may be another one by then, set by somebody else, and theirs stays. While an input method
 * is still composing a character, Enter belongs to it and keeps nothing.
 *
 * It goes out with the titles that the person knew of, so the server refuses it over any other one.
 * What is typed is kept in the browser until the server has it, so a reload and a server that is
 * away take nothing.
 */
export function RenameField({ page, title, onDone }: RenameFieldProps) {
  // The title as it was when the field opened. `title` follows what others change meanwhile.
  const [opened] = useState(title);
  const [start] = useState(() => startOf(page, title));
  const [known] = useState(() => knownWith(page, title));
  // What this field does not show, and must not take away.
  const [hidden] = useState(() => hiddenBehind(page, start));
  // Enter takes the field away, which also takes focus from it: only the first of the two counts.
  const done = useRef(false);
  // Whether what is kept for the page is what this field holds.
  const holdsKept = useRef(start !== opened);
  const keep = (text: string) => {
    const isAsOpened = onOneLine(text).trim() === opened;
    if (!isAsOpened) keepTitle(page, { title: text, known, hidden });
    else if (holdsKept.current) dropTitle(page);
    holdsKept.current = !isAsOpened;
  };
  const finish = (next: PageTitle | null) => {
    if (done.current) return;
    done.current = true;
    // Given up: what the field held is not to come back. What it did not show stays kept.
    if (next === null && holdsKept.current) dropTitle(page);
    onDone(next === null || next === opened ? null : { title: next, known });
  };

  function onKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    // The keys are the field's: the tree around it must not move, open or rename anything. The
    // key of the quick switcher is nobody's here, and goes on to whoever listens for it.
    if (!isSwitcherKey(event.nativeEvent)) event.stopPropagation();
    if (event.nativeEvent.isComposing) return;
    if (event.key === "Enter") finish(typed(event.currentTarget));
    if (event.key === "Escape") finish(null);
  }

  return (
    <input
      ref={takeFocus}
      aria-label="Title of the page"
      defaultValue={start}
      maxLength={PAGE_TITLE_MAX}
      dir="auto"
      placeholder="Untitled"
      onChange={(event) => keep(event.currentTarget.value)}
      onKeyDown={onKeyDown}
      onBlur={(event) => finish(typed(event.currentTarget))}
      onClick={(event) => event.stopPropagation()}
      className="h-6 min-w-0 flex-1 rounded-xs bg-canvas px-1 text-ink outline-2 -outline-offset-1 outline-accent-text pointer-coarse:h-8 pointer-coarse:text-body"
    />
  );
}
