import type { Editor } from "@tiptap/core";
import { useCallback, useLayoutEffect, useRef } from "react";

import { focusStill } from "@/lib/focus";
import { floating, isTouch, useFloating, type Where } from "../floating";
import { rangeOf } from "../kept";
import { useStore } from "../store";
import { useCanEdit } from "../useCanEdit";
import { useEditorValue } from "../useEditorValue";
import type { LinkShows } from "../shown/link/links";
import type { HelpDesk } from "../help/desk";
import type { LazyFormat } from "./lazy";
import { backToText } from "./marks";
import { type FormatState, formattingOf, type LinkEdit, markedText } from "./range";

interface ShownProps {
  editor: Editor;
  state: FormatState;
  lazy: LazyFormat;
}

/** What is said in the place of a bar or a field until what draws it has come. */
const note = `${floating} rounded-md border border-line bg-surface px-2 py-1 text-xs text-ink-muted shadow-md`;

const LOADING = "Loading…";
export const NO_BAR = "The bar for marked text could not be loaded";

/**
 * What stands for the bar over marked text while it is being fetched: that it is loading, where the
 * bar will be, and when it could not be fetched, that. The keys of the marks work meanwhile.
 */
function BarRoom({ editor, state, hasFailed }: Omit<ShownProps, "lazy"> & { hasFailed: boolean }) {
  const { marked } = useEditorValue(editor, formattingOf);
  const isMarking = useStore(state.isMarking);
  const editing = useStore(state.editing);
  const mayEdit = useCanEdit(editor);
  const place = useFloating(editor, markedText, isTouch() ? "below" : "above");
  if (marked === null || isMarking || editing !== null || !mayEdit) return null;
  return (
    <div ref={place} role="status" className={note}>
      {hasFailed ? NO_BAR : LOADING}
    </div>
  );
}

/** The bar over marked text, once what draws it has been fetched. Until then its place says so. */
export function Bar({ editor, state, lazy, desk }: ShownProps & { desk: HelpDesk | null }) {
  const fetched = useStore(lazy.state);
  if (fetched.is === "unasked") return null;
  if (fetched.is !== "here") {
    return <BarRoom editor={editor} state={state} hasFailed={fetched.is === "failed"} />;
  }
  const { FormatBar, TooltipProvider } = fetched.parts;
  // One delay for the buttons of the bar: once one tooltip is open, the next is there at once.
  return (
    <TooltipProvider>
      <FormatBar editor={editor} state={state} desk={desk} />
    </TooltipProvider>
  );
}

/**
 * What stands for the field of a link that was asked for before what draws it has been fetched:
 * the field itself, of which nothing is to be seen yet but that it is loading. It holds the
 * keyboard, so that what is typed meanwhile does not go into the page in place of the marked text,
 * and keeps it for the field that takes its place. Escape gives the keyboard back to the text, as
 * in the field.
 */
function FieldRoom({ editor, state, link }: Omit<ShownProps, "lazy"> & { link: LinkEdit }) {
  const room = useRef<HTMLInputElement>(null);
  const { kept } = link;
  // Without its text the room stays with the caret, which is where that text was.
  const where = useCallback<Where>(
    (now) => rangeOf(now, kept) ?? { from: now.selection.from, to: now.selection.to },
    [kept],
  );
  const place = useFloating(editor, where);
  useLayoutEffect(() => {
    const element = room.current;
    // It is no part of the text, and the page stays where it is.
    focusStill(element);
    return () => {
      // The field takes the keyboard itself. A link that was given up gives it back to the text,
      // and nobody chose that moment, so nothing is left marked for the next letter to replace.
      const isGivenUp = state.editing.get() === null && !editor.isDestroyed;
      if (isGivenUp && element === document.activeElement) backToText(editor, null);
    };
  }, [editor, state]);
  return (
    <div ref={place} className={note}>
      <input
        ref={room}
        aria-label="Address"
        className="sr-only"
        value={link.typed ?? ""}
        onChange={(event) => state.editing.set({ ...link, typed: event.target.value })}
        onKeyDown={(event) => {
          if (event.key !== "Escape") return;
          state.editing.set(null);
          backToText(editor, rangeOf(editor.state, link.kept));
        }}
      />
      <span role="status">{LOADING}</span>
    </div>
  );
}

/**
 * The bar under a link and the field for its address, once what draws them has been fetched. A
 * field that is asked for before that has its room, and opens in it. With `links`, the bar also
 * offers to show a link that is alone on its line as a preview or a player.
 */
export function Links({ editor, state, lazy, links }: ShownProps & { links: LinkShows | null }) {
  const fetched = useStore(lazy.state);
  const editing = useStore(state.editing);
  if (fetched.is === "here") {
    const { LinkEditor, TooltipProvider } = fetched.parts;
    return (
      <TooltipProvider>
        <LinkEditor editor={editor} state={state} links={links} />
      </TooltipProvider>
    );
  }
  return editing && <FieldRoom editor={editor} state={state} link={editing} />;
}
