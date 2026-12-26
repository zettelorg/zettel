import type { Editor } from "@tiptap/core";
import { useLayoutEffect, useRef } from "react";

import { rangeOf } from "../kept";
import { useStore } from "../store";
import type { LazyFormat } from "./lazy";
import { backToText } from "./marks";
import type { FormatState, LinkEdit } from "./range";

interface ShownProps {
  editor: Editor;
  state: FormatState;
  lazy: LazyFormat;
}

/** The bar over marked text, once what draws it has been fetched. Until then there is none. */
export function Bar({ editor, state, lazy }: ShownProps) {
  const fetched = useStore(lazy.state);
  if (fetched.is !== "here") return null;
  const { FormatBar } = fetched.parts;
  return <FormatBar editor={editor} state={state} />;
}

/**
 * What stands for the field of a link that was asked for before what draws it has been fetched:
 * the field itself, with nothing to see of it yet. It holds the keyboard, so that what is typed
 * meanwhile does not go into the page in place of the marked text, and keeps it for the field that
 * takes its place. Escape gives the keyboard back to the text, as in the field.
 */
function FieldRoom({ editor, state, link }: Omit<ShownProps, "lazy"> & { link: LinkEdit }) {
  const room = useRef<HTMLInputElement>(null);
  useLayoutEffect(() => {
    const element = room.current;
    // It is no part of the text, and the page stays where it is.
    element?.focus({ preventScroll: true });
    return () => {
      // The field takes the keyboard itself. A link that was given up gives it back to the text,
      // and nobody chose that moment, so nothing is left marked for the next letter to replace.
      const isGivenUp = state.editing.get() === null && !editor.isDestroyed;
      if (isGivenUp && element === document.activeElement) backToText(editor, null);
    };
  }, [editor, state]);
  return (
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
  );
}

/**
 * The bar under a link and the field for its address, once what draws them has been fetched. A
 * field that is asked for before that has its room, and opens in it.
 */
export function Links({ editor, state, lazy }: ShownProps) {
  const fetched = useStore(lazy.state);
  const editing = useStore(state.editing);
  if (fetched.is === "here") {
    const { LinkEditor } = fetched.parts;
    return <LinkEditor editor={editor} state={state} />;
  }
  return editing && <FieldRoom editor={editor} state={state} link={editing} />;
}
